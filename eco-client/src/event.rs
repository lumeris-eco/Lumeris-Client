//! What an NPC's script shows: one thing after the other, each when the one before is done.
//!
//! From eco.exe: the queue `0x883310`, `0x884eb0` and `0x88b620`, whether it runs `0x88c010`, text `0x6c9c00`, `0x6ca790`, `0x6cb7f0` and
//! `0x6cbc70`, choice `0x6ca4d0`, `0x6cb2f0` and `0x6cc650`, input `0x6cb600` and `0x6cc740`, pictures `0x6cd6c0`.

use crate::bottom;
use crate::create_ui::Lists;
use crate::text::{BROWN, Text};
use crate::ui::{
    Art, CANCEL, Command, Control, Desktop, Fade, Font, Input, Kind, List, OK, Sheet, Sprite,
    Window, message_box, question,
};
use crate::wipe;
use eco_protocol::garden::Garden;
use eco_protocol::goods::Goods;
use eco_protocol::map::News;
use eco_protocol::quest::Quest;
use eco_protocol::script::{Choice, Script, Speech, answer, choose};
use eco_protocol::world::World;
use std::collections::VecDeque;

pub const TALK: u16 = 0x200;
const CHOICE: u16 = 0x201;
const INPUT: u16 = 0x202;
const SURE: u16 = 0x203;
/// The windows in here.
pub const WINDOWS: std::ops::RangeInclusive<u16> = TALK..=SURE;

pub const BACK: u16 = 7;
pub const ON: u16 = 8;
const ROWS: u16 = 10;
const BAR: u16 = 11;
const EDIT: u16 = 12;

/// When a choice opens.
const CHIME: u32 = 2030;

/// Rows on a page, letters in a row, and its width (`0x6c9c00`).
const USUAL: (usize, usize, i32) = (10, 36, 252);
/// Rows, letters and width in the box at the bottom (`0x55f7b0`).
const BOTTOM: (usize, usize, i32) = (7, 63, 447);
const LETTER_SECONDS: f32 = 0.05;
const ALL: f32 = f32::INFINITY;
const CHOICE_ROWS: usize = 9;

pub type Row = Vec<(u32, String)>;

enum Step {
    Say(Vec<Speech>),
    Choose(Choice),
    Ask(String, u32),
    Wait(f32),
    /// What is said from here on shows in the box at the bottom, or in the usual window.
    Bottom(bool),
    Fade {
        cover: bool,
        white: bool,
        wipe: u8,
        seconds: f32,
        way: u8,
    },
    /// Something that would happen at once without a script.
    News(News),
    End,
}

/// What has to end before the next step.
enum Wait {
    Time(f32),
    Fade,
    Talk {
        pages: Vec<Vec<Row>>,
        page: usize,
        speech: Speech,
        /// In the box at the bottom: for how long the page has been there. All shows after [`ALL`].
        typed: Option<f32>,
    },
    Choice {
        choice: Choice,
        /// Seconds.
        left: Option<f32>,
        first: usize,
    },
    Input {
        max: usize,
        checked: bool,
    },
}

/// What the script does to the map.
pub enum Deed {
    Send(Vec<u8>),
    Sound(u32),
    News(News),
    /// The speaker moves while it talks. None: as usual again.
    Motion(u32, Option<u16>, bool),
}

#[derive(Default)]
pub struct Event {
    /// The script goes on.
    running: bool,
    /// A click was sent and not answered.
    asked: bool,
    steps: VecDeque<Step>,
    wait: Option<Wait>,
    speeches: Vec<Speech>,
    override_portrait: Option<u32>,
    /// The NPC that was clicked last.
    clicked: Option<u32>,
    /// Whose large picture belongs to what is open.
    pub portrait: Option<u32>,
    talk_at: Option<(i32, i32)>,
    choice_at: Option<(i32, i32)>,
    bottom: bool,
    /// The small picture in the box at the bottom.
    pub face: Option<u32>,
    /// Another page has to be shown.
    turned: bool,
}

/// `0xcd0b74`, by the two letters after the dollar.
fn color(letters: &str) -> Option<u32> {
    Some(
        0xFF00_0000
            | match letters {
                "CD" => 0x86_411F,
                "CK" => 0,
                "CW" => 0xFF_FFFF,
                "CR" | "DH" => 0xFF_0000,
                "CG" | "DS" => 0x00_7E00,
                "CB" => 0x00_0099,
                "CC" | "DC" => 0x00_9999,
                "CM" | "DE" => 0xFF_00FF,
                "CY" | "DF" => 0x99_00CC,
                "CL" | "DM" => 0x00_AA00,
                "CO" | "DI" => 0xFF_6600,
                "CS" | "DL" => 0x70_8090,
                "CT" | "DB" => 0xFF_6347,
                "CV" | "DQ" => 0xEE_82EE,
                _ => return None,
            },
    )
}

/// Breaks what is said into rows and pages. Colours go on from piece to piece.
fn pages(
    speeches: &[Speech],
    font: &Text,
    (most_rows, most_letters, most_width): (usize, usize, i32),
) -> Vec<Vec<Row>> {
    let mut pages: Vec<Vec<Row>> = vec![vec![Row::new()]];
    let (mut now, mut letters, mut width) = (BROWN, 0, 0);
    let new_row = |pages: &mut Vec<Vec<Row>>, page: bool| {
        let last = pages.last_mut().expect("never empty");
        if page || last.len() == most_rows {
            pages.push(vec![Row::new()]);
        } else {
            last.push(Row::new());
        }
    };
    for text in speeches.iter().flat_map(|s| &s.texts) {
        let mut rest = text.as_str();
        while let Some(c) = rest.chars().next() {
            if let Some(code) = rest.strip_prefix('$') {
                let row = code.strip_prefix('R').map(|r| (r, false));
                if let Some((r, page)) = row.or(code.strip_prefix('P').map(|r| (r, true))) {
                    new_row(&mut pages, page);
                    (rest, letters, width) = (r, 0, 0);
                    continue;
                }
                if let Some(c) = code.get(..2).and_then(color) {
                    (now, rest) = (c, &code[2..]);
                    continue;
                }
            }
            rest = &rest[c.len_utf8()..];
            let advance = font.advance(c);
            if letters == most_letters || width > most_width {
                new_row(&mut pages, false);
                (letters, width) = (0, 0);
            }
            (letters, width) = (letters + 1, width + advance);
            let row = pages.last_mut().and_then(|p| p.last_mut());
            let row = row.expect("never empty");
            match row.last_mut() {
                Some((color, run)) if *color == now => run.push(c),
                _ => row.push((now, c.into())),
            }
        }
    }
    pages
}

/// Longest answer, in letters of half width.
fn longest(kind: u32) -> usize {
    match kind {
        2 => 12,
        5 => 124,
        6 => 6,
        7 => 22,
        8 => 60,
        9 => 30,
        10 => 10,
        11 => 128,
        12 => 2,
        _ => 24,
    }
}

fn half_widths(text: &str) -> usize {
    text.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum()
}

impl Event {
    /// The player only watches: no walking, no other clicks on the map.
    pub fn busy(&self) -> bool {
        self.running || !self.steps.is_empty() || self.wait.is_some()
    }

    pub fn can_start(&self) -> bool {
        !self.busy() && !self.asked
    }

    /// A click on this NPC is on its way to the server.
    pub fn start(&mut self, npc: u32) {
        (self.asked, self.clicked) = (true, Some(npc));
    }

    /// On another map no script runs, and no answer is awaited any more (`0x9112b0`, `0x911850`, `0x819be0`).
    /// Deviation: the client also forgets the steps that are left. Here they still come, so that a fade or an end that was
    /// sent right after the map is not lost.
    pub fn arrive(&mut self) {
        (self.asked, self.running, self.bottom) = (false, false, false);
        (self.clicked, self.override_portrait) = (None, None);
    }

    /// The player has died: no script goes on, and what it shows closes (`0x884a80`, `0x6ca380`).
    pub fn end(&mut self, desktop: &mut Desktop) {
        WINDOWS.for_each(|id| desktop.close(id));
        if self.bottom || self.face.is_some() {
            desktop.shelve(false);
        }
        *self = Self {
            talk_at: self.talk_at,
            choice_at: self.choice_at,
            ..Self::default()
        };
    }

    /// Keeps news back that have to wait for the script. Gives them back if they do not.
    pub fn hold(&mut self, news: News) -> Option<News> {
        let waits = match news {
            News::ChangeMap { .. }
            | News::Garden(Garden::Enter { .. } | Garden::Flight { .. })
            | News::Quest(Quest::Offers(_) | Quest::Open) => self.busy(),
            News::ShowNpc { .. } | News::HideNpc(_) => self.running,
            News::Effect(ref effect) => self.running && effect.waits(),
            // Even without a script it is a step of one.
            News::Music { .. } => true,
            // Kinds 0x12 and 0x13 of the queue.
            News::World(World::Window { waits, .. } | World::Mask { waits, .. }) => waits,
            News::Goods(Goods::Buy { .. } | Goods::Sell { .. }) => self.busy(),
            _ => false,
        };
        if !waits {
            return Some(news);
        }
        self.steps.push_back(Step::News(news));
        None
    }

    pub fn hear(&mut self, script: Script) {
        let step = match script {
            Script::Begin => return self.running = true,
            Script::Heard => return self.asked = false,
            Script::End => {
                (self.running, self.override_portrait) = (false, None);
                Step::End
            }
            Script::Portrait(npc) => return self.override_portrait = npc,
            Script::Clear => return self.speeches.clear(),
            Script::Speak(speech) => {
                if self.speeches.len() < 48 {
                    self.speeches.push(speech);
                }
                return;
            }
            Script::Show if self.speeches.is_empty() => return,
            Script::Show => Step::Say(std::mem::take(&mut self.speeches)),
            Script::Choose(choice) => Step::Choose(choice),
            Script::Ask { title, kind } => Step::Ask(title, kind),
            Script::Bottom { on, waits: false } => return self.bottom = on,
            Script::Bottom { on, .. } => Step::Bottom(on),
            Script::Wait(ms) => Step::Wait(ms as f32 / 1000.0),
            Script::Fade {
                cover,
                white,
                wipe,
                milliseconds,
                way,
            } => Step::Fade {
                cover,
                white,
                wipe,
                way,
                seconds: if milliseconds <= 0 { 300 } else { milliseconds } as f32 / 1000.0,
            },
            Script::Motion {
                actor,
                motion,
                repeat,
                speed,
            } => Step::News(News::Motion {
                actor,
                motion,
                repeat,
                speed,
            }),
            script => Step::News(News::Script(script)),
        };
        self.steps.push_back(step);
    }

    pub fn update(
        &mut self,
        dt: f32,
        desktop: &mut Desktop,
        fade: &mut Fade,
        text: &Text,
    ) -> Vec<Deed> {
        let mut deeds = Vec::new();
        match &mut self.wait {
            Some(Wait::Time(left)) => {
                *left -= dt;
                if *left < 0.0 {
                    self.wait = None;
                }
            }
            Some(Wait::Fade) if !fade.running() => self.wait = None,
            // It acts when the mouse is let go of (`0x5609f0`), and shows all of the page first.
            Some(Wait::Talk {
                pages,
                page,
                typed: Some(typed),
                ..
            }) => {
                let letters = |typed: f32| (typed / LETTER_SECONDS) as usize;
                let all: usize = pages[*page]
                    .iter()
                    .flatten()
                    .map(|(_, r)| r.chars().count())
                    .sum();
                let before = letters(*typed);
                *typed += dt;
                if desktop.body == Some(TALK) && !desktop.down {
                    desktop.body = None;
                    match before < all {
                        true => *typed = ALL,
                        false => self.turn_page(true, desktop, &mut deeds),
                    }
                }
                let more = matches!(self.wait, Some(Wait::Talk { typed: Some(t), .. }) if before < all && letters(t) > before);
                if std::mem::take(&mut self.turned) || more {
                    self.show_page(desktop, text);
                }
            }
            Some(Wait::Talk { .. }) if desktop.body.take() == Some(TALK) => {
                self.turn_page(true, desktop, &mut deeds);
                if std::mem::take(&mut self.turned) {
                    self.show_page(desktop, text);
                }
            }
            Some(Wait::Choice { left, first, .. }) => {
                if let Some(left) = left {
                    *left -= dt;
                    if *left < 0.0 {
                        deeds.extend(self.chosen(None, desktop));
                        return deeds;
                    }
                }
                if let Some(window) = desktop.window(CHOICE) {
                    link(window, first);
                    let chosen = window.controls.iter().any(|c| match &c.kind {
                        Kind::List(list) => list.selected < list.rows.len(),
                        _ => false,
                    });
                    window.enable(OK, chosen);
                }
            }
            _ => {}
        }
        while self.wait.is_none()
            && let Some(step) = self.steps.pop_front()
        {
            self.begin(step, desktop, fade, text, &mut deeds);
        }
        deeds
    }

    fn begin(
        &mut self,
        step: Step,
        desktop: &mut Desktop,
        fade: &mut Fade,
        text: &Text,
        deeds: &mut Vec<Deed>,
    ) {
        match step {
            Step::Say(speeches) => {
                let speech = speeches.last().cloned().unwrap_or_default();
                if speech.motion >= 0 {
                    let repeat = speech.end_motion != 0;
                    let motion = Some(speech.motion as u16);
                    deeds.push(Deed::Motion(speech.npc, motion, repeat));
                }
                self.portrait = self.override_portrait.or(Some(speech.npc));
                let limits = match self.bottom {
                    true => {
                        self.face = Some(speech.face);
                        desktop.shelve(true);
                        BOTTOM
                    }
                    false => USUAL,
                };
                self.wait = Some(Wait::Talk {
                    pages: pages(&speeches, text, limits),
                    page: 0,
                    speech,
                    typed: self.bottom.then_some(0.0),
                });
                self.show_page(desktop, text);
            }
            Step::Choose(choice) => {
                deeds.push(Deed::Sound(CHIME));
                self.portrait = self.override_portrait.or(self.clicked);
                desktop.open(choice_window(&choice, self.choice_at, desktop.size));
                let left = (choice.timeout > 0).then_some(choice.timeout as f32);
                self.wait = Some(Wait::Choice {
                    choice,
                    left,
                    first: 0,
                });
            }
            Step::Ask(title, kind) => {
                let max = longest(kind);
                desktop.open(input_window(title, kind, max, text, desktop.size));
                self.wait = Some(Wait::Input {
                    max,
                    checked: kind != 3,
                });
            }
            Step::Wait(seconds) => self.wait = Some(Wait::Time(seconds)),
            Step::Fade {
                cover,
                white,
                wipe,
                seconds,
                way,
            } => {
                fade.way = way;
                match cover {
                    true => {
                        fade.cover_in(seconds);
                        (fade.white, fade.wipe) = (white, wipe);
                    }
                    false => {
                        fade.show_in(seconds);
                        fade.wipe = wipe::back(wipe);
                    }
                }
                self.wait = Some(Wait::Fade);
            }
            Step::News(news) => deeds.push(Deed::News(news)),
            Step::Bottom(on) => self.bottom = on,
            Step::End => (self.portrait, self.bottom) = (None, false),
        }
    }

    fn show_page(&mut self, desktop: &mut Desktop, text: &Text) {
        let Some(Wait::Talk {
            pages,
            page,
            speech,
            typed,
        }) = &self.wait
        else {
            return;
        };
        if let Some(typed) = typed {
            let letters = (typed / LETTER_SECONDS) as usize;
            let ends = (*page > 0, page + 1 == pages.len());
            let window = bottom::window(&pages[*page], letters, &speech.name, ends, text);
            // While it writes, the mouse may be down on it.
            return match desktop.window(TALK).filter(|_| *typed > 0.0) {
                Some(open) => open.art = window.art,
                None => desktop.open(bottom::place(window, desktop.size)),
            };
        }
        let (width, height) = desktop.size;
        let at = desktop.window(TALK).map(|w| w.at).or(self.talk_at);
        let mut window = Window {
            id: TALK,
            at: at.unwrap_or((width - 410, (height - 384) / 2)),
            size: (400, 384),
            bare: true,
            whole: true,
            above: true,
            ..Default::default()
        };
        let back = Sprite(Sheet::Talk, [0, 0, 400, 384]);
        window.art.push(Art::Sprite(back, (0, 0)));
        for (row, y) in pages[*page].iter().zip((88..).step_by(19)) {
            let mut x = 32;
            for (color, run) in row {
                let shadow = *color == 0xFFFF_FFFF;
                let art = Art::Text(Font::Usual, (x, y), run.clone(), *color, shadow);
                window.art.push(art);
                x += text.width(run);
            }
        }
        // The picture has a field for it.
        let at = (198 - text.width(&speech.name) / 2, 40);
        window.art.push(Art::Text(
            Font::Usual,
            at,
            speech.name.clone(),
            BROWN,
            false,
        ));
        let button = |id, x, u| Control::button(id, [x, 349, 56, 16], Sheet::TalkButtons, (u, 74));
        if *page > 0 {
            window.controls.push(button(BACK, 72, 200));
        }
        let last = page + 1 == pages.len();
        let on = button(ON, 272, if last { 88 } else { 144 });
        window.controls.push(on);
        window.focus_on(ON);
        desktop.open(window);
    }

    fn turn_page(&mut self, on: bool, desktop: &mut Desktop, deeds: &mut Vec<Deed>) {
        let Some(Wait::Talk {
            pages,
            page,
            speech,
            typed,
        }) = &mut self.wait
        else {
            return;
        };
        if on && *page + 1 == pages.len() {
            match speech.end_motion {
                ..0 => deeds.push(Deed::Motion(speech.npc, None, true)),
                0 => {}
                m if m == speech.motion => {}
                m => deeds.push(Deed::Motion(speech.npc, Some(m as u16), true)),
            }
            match typed {
                Some(_) => desktop.shelve(false),
                None => self.talk_at = desktop.window(TALK).map(|w| w.at),
            }
            desktop.close(TALK);
            self.face = None;
            (self.wait, self.portrait) = (None, None);
            return;
        }
        *typed = typed.map(|_| 0.0);
        *page = if on {
            *page + 1
        } else {
            page.saturating_sub(1)
        };
        self.turned = true;
    }

    /// Answers a choice.
    fn chosen(&mut self, row: Option<usize>, desktop: &mut Desktop) -> Option<Deed> {
        let Some(Wait::Choice { choice, .. }) = &self.wait else {
            return None;
        };
        let packet = choose(choice, row);
        self.choice_at = desktop.window(CHOICE).map(|w| w.at);
        desktop.close(CHOICE);
        desktop.close(SURE);
        (self.wait, self.portrait) = (None, None);
        Some(Deed::Send(packet))
    }

    /// A control of one of these windows was used.
    pub fn command(
        &mut self,
        command: Command,
        desktop: &mut Desktop,
        lists: &Lists,
        too_long: &str,
        text: &Text,
    ) -> Vec<Deed> {
        let mut deeds = Vec::new();
        match command {
            (TALK, id) => {
                self.turn_page(id == ON, desktop, &mut deeds);
            }
            (CHOICE, OK) => {
                let row = selected(desktop);
                let Some(Wait::Choice { choice, .. }) = &self.wait else {
                    return deeds;
                };
                let Some(label) = row.and_then(|row| choice.rows.get(row)) else {
                    return deeds;
                };
                if choice.confirm.is_empty() {
                    deeds.extend(self.chosen(row, desktop));
                } else {
                    let message = choice.confirm.replacen("%s", label, 1);
                    desktop.open(question(SURE, &message, text, desktop.size));
                }
            }
            (CHOICE, _) => deeds.extend(self.chosen(None, desktop)),
            (SURE, OK) => {
                let row = selected(desktop);
                deeds.extend(self.chosen(row, desktop));
            }
            (SURE, _) => {
                desktop.close(SURE);
                desktop.show(CHOICE);
            }
            (INPUT, control) => {
                let Some(Wait::Input { max, checked }) = self.wait else {
                    return deeds;
                };
                let Some(window) = desktop.window(INPUT) else {
                    return deeds;
                };
                let mut typed = String::new();
                if control != CANCEL {
                    window.focus_on(EDIT);
                    let Some(Kind::Input(input)) = window.control(EDIT).map(|c| &mut c.kind) else {
                        return deeds;
                    };
                    typed = input.text();
                    if checked && lists.forbids(&typed) {
                        input.set("");
                        return deeds;
                    }
                    if typed.is_empty() {
                        return deeds;
                    }
                }
                match answer(&typed).filter(|_| half_widths(&typed) <= max) {
                    Some(packet) => {
                        desktop.close(INPUT);
                        self.wait = None;
                        deeds.push(Deed::Send(packet));
                    }
                    None => desktop.open(message_box(too_long, text, desktop.size)),
                }
            }
            _ => {}
        }
        if std::mem::take(&mut self.turned) {
            self.show_page(desktop, text);
        }
        deeds
    }
}

/// The row that is chosen in the window.
fn selected(desktop: &mut Desktop) -> Option<usize> {
    match &desktop.window(CHOICE)?.control(ROWS)?.kind {
        Kind::List(list) => Some(list.selected),
        _ => None,
    }
}

/// Keeps the list and its scroll bar together: whichever was moved takes the other along.
pub fn link(window: &mut Window, before: &mut usize) {
    let mut firsts = window
        .controls
        .iter_mut()
        .filter_map(|c| match &mut c.kind {
            Kind::List(list) => Some(&mut list.first),
            Kind::Scroll { first, .. } => Some(first),
            _ => None,
        });
    let (Some(a), Some(b)) = (firsts.next(), firsts.next()) else {
        return;
    };
    let moved = if a != before { *a } else { *b };
    (*a, *b, *before) = (moved, moved, moved);
}

fn choice_window(choice: &Choice, at: Option<(i32, i32)>, (width, height): (i32, i32)) -> Window {
    let view = choice.rows.len().clamp(1, CHOICE_ROWS);
    let bottom = 20 + 16 * view as i32;
    let (w, h) = (340, bottom + 32);
    let only = if choice.rows.len() == 1 {
        0
    } else {
        usize::MAX
    };
    let mut list = List::new(choice.rows.clone(), only);
    list.plain = true;
    let button = |id, x, u| Control::button(id, [x, bottom + 8, 56, 16], Sheet::Buttons, (u, 0));
    let mut window = Window {
        id: CHOICE,
        at: at.unwrap_or(((width - w) / 2, (height - h) / 2)),
        size: (w, h),
        title: Some(choice.title.clone()),
        above: true,
        controls: vec![
            Control {
                id: ROWS,
                rect: [4, 20, w - 24, bottom],
                kind: Kind::List(list),
            },
            Control {
                id: BAR,
                rect: [w - 20, 24, w - 4, bottom - 4],
                kind: Kind::Scroll {
                    rows: choice.rows.len(),
                    view: CHOICE_ROWS,
                    first: 0,
                },
            },
        ],
        ..Default::default()
    };
    if choice.can_cancel {
        window.controls.push(button(OK, w - 148, 0));
        window.controls.push(button(CANCEL, w - 84, 56));
    } else {
        window.controls.push(button(OK, w - 84, 0));
    }
    window.enable(OK, only == 0);
    window.focus_on(ROWS);
    window
}

fn input_window(
    title: String,
    kind: u32,
    max: usize,
    text: &Text,
    (width, height): (i32, i32),
) -> Window {
    let mut input = Input::plain(max, text);
    (input.ascii, input.digits) = (false, matches!(kind, 2 | 6 | 10 | 12));
    input.money = kind == 2;
    let button = |id, x, u| Control::button(id, [x, 25, 56, 16], Sheet::Buttons, (u, 0));
    let mut window = Window {
        id: INPUT,
        at: ((width - 286) / 2, (height - 52) / 2),
        size: (286, 52),
        plain: true,
        title: Some(title),
        above: true,
        controls: vec![
            Control {
                id: EDIT,
                rect: [6, 22, 147, 44],
                kind: Kind::Input(input),
            },
            button(OK, 156, 0),
            button(CANCEL, 220, 56),
        ],
        ..Default::default()
    };
    window.focus_on(EDIT);
    window
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::LINE;
    use std::path::Path;
    use winit::keyboard::NamedKey;

    fn say(text: &str) -> [Script; 3] {
        let speech = Speech {
            npc: 7,
            texts: vec![text.into()],
            motion: 131,
            end_motion: -1,
            name: "N".into(),
            face: 1,
        };
        [Script::Clear, Script::Speak(speech), Script::Show]
    }

    #[test]
    fn colours_rows_and_pages() {
        let font = Text::open(LINE).unwrap();
        let speech = |text: &str| Speech {
            texts: vec![text.into()],
            ..Default::default()
        };
        let red = 0xFFFF_0000;
        let broken = pages(&[speech("a$CRb$Rc$Pd$x"), speech("e")], &font, USUAL);
        let run = |color, text: &str| (color, text.to_owned());
        let first = vec![vec![run(BROWN, "a"), run(red, "b")], vec![run(red, "c")]];
        assert_eq!(broken, [first, vec![vec![run(red, "d$xe")]]]);
        // No row is longer than 36 letters, and no page than ten rows.
        let long = pages(&[speech(&"i".repeat(36 * 11))], &font, USUAL);
        assert_eq!((long.len(), long[0].len(), long[1].len()), (2, 10, 1));
        assert_eq!(pages(&[speech("$")], &font, USUAL), [[[run(BROWN, "$")]]]);
    }

    #[test]
    fn one_thing_after_the_other() {
        let font = Text::open(LINE).unwrap();
        let lists = Lists::open(Path::new("../../data")).unwrap();
        let (mut event, mut desktop) = (Event::default(), Desktop::default());
        desktop.resize((1024, 768));
        let mut fade = Fade::default();
        event.start(7);
        assert!(!event.can_start());
        let choice = Choice {
            title: "Q".into(),
            order: vec![0, 1],
            rows: vec!["A".into(), "B".into()],
            confirm: "Really %s?".into(),
            can_cancel: true,
            timeout: 0,
        };
        let ask = Script::Ask {
            title: "Amount".into(),
            kind: 2,
        };
        let talk = say("One$PTwo");
        let packets = [Script::Heard, Script::Begin].into_iter().chain(talk);
        for script in packets.chain([Script::Choose(choice), ask, Script::End]) {
            event.hear(script);
        }
        assert!(event.busy());
        let mut frame =
            |event: &mut Event, desktop: &mut Desktop| event.update(0.1, desktop, &mut fade, &font);
        let press = |event: &mut Event, desktop: &mut Desktop, key| {
            let command = desktop.key_down(key, false).or(desktop.key_up(key));
            let command = command.expect("nothing happened");
            event.command(command, desktop, &lists, "", &font)
        };
        let deeds = frame(&mut event, &mut desktop);
        assert!(matches!(deeds[..], [Deed::Motion(7, Some(131), true)]));
        assert_eq!(event.portrait, Some(7));
        assert!(frame(&mut event, &mut desktop).is_empty(), "waits");
        assert!(press(&mut event, &mut desktop, NamedKey::Enter).is_empty());
        assert!(desktop.window(TALK).unwrap().control(BACK).is_some());
        let deeds = press(&mut event, &mut desktop, NamedKey::Enter);
        assert!(matches!(deeds[..], [Deed::Motion(7, None, true)]));

        let deeds = frame(&mut event, &mut desktop);
        assert!(matches!(deeds[..], [Deed::Sound(CHIME)]));
        assert!(
            press(&mut event, &mut desktop, NamedKey::Enter).is_empty(),
            "no row yet"
        );
        desktop.key_down(NamedKey::ArrowDown, false);
        desktop.key_down(NamedKey::ArrowDown, false);
        frame(&mut event, &mut desktop);
        assert!(
            press(&mut event, &mut desktop, NamedKey::Enter).is_empty(),
            "asks"
        );
        desktop.key_down(NamedKey::Tab, false);
        let deeds = press(&mut event, &mut desktop, NamedKey::Enter);
        assert!(matches!(&deeds[..], [Deed::Send(p)] if p == &[0x05, 0xF7, 2]));

        frame(&mut event, &mut desktop);
        desktop.typed("01a2");
        let deeds = press(&mut event, &mut desktop, NamedKey::Enter);
        assert!(matches!(&deeds[..], [Deed::Send(p)] if p == b"\x05\xF5\x0312\0"));
        frame(&mut event, &mut desktop);
        assert!(event.can_start());
    }

    #[test]
    fn another_map_ends_the_script() {
        let mut event = Event::default();
        event.start(7);
        event.hear(Script::Begin);
        event.hear(Script::Portrait(Some(8)));
        event.hear(Script::Bottom {
            on: true,
            waits: false,
        });
        assert!(event.busy() && !event.can_start() && event.bottom);
        event.arrive();
        assert!(event.can_start() && !event.bottom);
        assert_eq!((event.clicked, event.override_portrait), (None, None));
    }

    #[test]
    fn the_box_at_the_bottom_writes_letter_by_letter() {
        let font = Text::open(LINE).unwrap();
        let (mut event, mut desktop) = (Event::default(), Desktop::default());
        desktop.resize((1024, 768));
        desktop.open(Window {
            id: 3,
            ..Default::default()
        });
        let mut fade = Fade::default();
        let on = Script::Bottom {
            on: true,
            waits: true,
        };
        let talk = say("One$PTwo");
        for script in [Script::Begin, on].into_iter().chain(talk) {
            event.hear(script);
        }
        event.hear(Script::End);
        let mut frame = |event: &mut Event, desktop: &mut Desktop, dt| {
            event.update(dt, desktop, &mut fade, &font);
            let window = desktop.window(TALK)?;
            let texts = window.art.iter().filter_map(|art| match art {
                Art::Text(_, _, text, ..) => Some(text.as_str()),
                _ => None,
            });
            Some(texts.skip(1).collect::<String>())
        };
        assert_eq!(frame(&mut event, &mut desktop, 0.0).as_deref(), Some(""));
        assert_eq!(event.face, Some(1));
        assert_eq!(desktop.window(TALK).unwrap().at, (62, 482));
        assert!(desktop.window(3).unwrap().shelved);
        assert_eq!(frame(&mut event, &mut desktop, 0.11).as_deref(), Some("On"));
        let click = |desktop: &mut Desktop| {
            desktop.mouse_move(300, 600);
            desktop.mouse_down();
        };
        click(&mut desktop);
        assert_eq!(frame(&mut event, &mut desktop, 0.0).as_deref(), Some("On"));
        desktop.mouse_up();
        let click = |desktop: &mut Desktop| {
            click(desktop);
            desktop.mouse_up();
        };
        assert_eq!(frame(&mut event, &mut desktop, 0.0).as_deref(), Some("One"));
        click(&mut desktop);
        assert_eq!(frame(&mut event, &mut desktop, 0.0).as_deref(), Some(""));
        click(&mut desktop);
        assert_eq!(frame(&mut event, &mut desktop, 0.0).as_deref(), Some("Two"));
        click(&mut desktop);
        assert_eq!(frame(&mut event, &mut desktop, 0.0), None);
        assert!(!desktop.window(3).unwrap().shelved);
        assert!(event.can_start() && !event.bottom && event.face.is_none());
    }

    #[test]
    fn death_ends_a_script() {
        let font = crate::text::Text::open(crate::text::LINE).unwrap();
        let (mut event, mut desktop) = (Event::default(), Desktop::default());
        desktop.open(Window {
            id: 3,
            ..Default::default()
        });
        let on = Script::Bottom {
            on: true,
            waits: true,
        };
        for script in [Script::Begin, on].into_iter().chain(say("One$PTwo")) {
            event.hear(script);
        }
        event.hear(Script::Wait(1000));
        event.update(0.0, &mut desktop, &mut Fade::default(), &font);
        event.update(0.0, &mut desktop, &mut Fade::default(), &font);
        assert!(desktop.window(TALK).is_some() && desktop.window(3).unwrap().shelved);
        event.end(&mut desktop);
        assert!(desktop.window(TALK).is_none() && !desktop.window(3).unwrap().shelved);
        assert!(event.can_start() && event.face.is_none() && event.portrait.is_none());
    }
}
