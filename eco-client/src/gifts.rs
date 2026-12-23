//! Gifts: the picture that says there are some, the window for mail and gifts, and one gift.
//!
//! From eco.exe: gifts `0x6f75f0`, `0x6f6430` and `0x6f6830`, picture `0x6f7230`, window `0x766af0`, `0x7696d0` and `0x765fe0`, one gift
//! `0x6f69a0`.

use crate::actor::Loader;
use crate::hud;
use crate::info::Texts;
use crate::journey::{Deed, frame, head, spot};
use crate::look::Tables;
use crate::stock::{Stock, as_new, cross};
use crate::text::BROWN;
use crate::ui::{
    Art, At, CLOSE, Command, Control, Desktop, Font, Kind, LOCK, List, OK, Painter, Sheet, Sprite,
    Window, caption, text,
};
use eco_protocol::journey::{Gift, Journey, open_gift};
use std::cmp::Ordering;

const ICON: u16 = 0x13F3;
const MAIL: u16 = 0x3B6;
const READ: u16 = 0x3070;
/// Boxes: a gift that is empty, and one that is not, is thrown away.
const EMPTY_BOX: u16 = 0x3073;
const FULL_BOX: u16 = 0x3074;
pub const WINDOWS: [u16; 5] = [ICON, MAIL, READ, EMPTY_BOX, FULL_BOX];

const TABS: u16 = 0x100;
const HEADS: u16 = 0x110;
const LIST: u16 = 0x130;
const BAR: u16 = 0x386;
const DELETE: u16 = 0x131;
const TAKE: u16 = 0x132;
const GIFTS: u16 = 2;
const ROWS: usize = 10;
const GREEN: u32 = 0xFF00_AA00;
const COLUMNS: [(i32, i32); 3] = [(9, 117), (118, 382), (383, 578)];

pub struct Gifts {
    /// And whether it was read.
    all: Vec<(Gift, bool)>,
    tab: u16,
    /// The column that they are sorted by, and whether from the end.
    order: Option<(usize, bool)>,
    /// The one in the window.
    open: Option<u32>,
    throws: Option<u32>,
    /// Windows to open in the next frame.
    opens: Vec<u16>,
}

impl Default for Gifts {
    fn default() -> Self {
        Self {
            all: Vec::new(),
            tab: GIFTS,
            order: None,
            open: None,
            throws: None,
            opens: Vec::new(),
        }
    }
}

/// `0x7696d0`. `days`: the names of the days, from Sunday.
/// TODO: it is the time in Greenwich, take the local one once there is a library for it.
fn date(seconds: u32, day: impl Fn(u32) -> String) -> String {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Days since the first of March of the year 0.
    let n = days + 719_468;
    let era = n / 146_097;
    let of_era = n % 146_097;
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let m = (5 * of_year + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    let year = year + era * 400 + u32::from(month <= 2);
    let (date, day) = (of_year - (153 * m + 2) / 5 + 1, day((days + 4) % 7));
    let (hour, minute, second) = (rest / 3600, rest / 60 % 60, rest % 60);
    format!("{year:04}/{month:02}/{date:02}({day}) {hour:02}:{minute:02}:{second:02}")
}

impl Gifts {
    pub fn hear(&mut self, news: &Journey, desktop: &mut Desktop) -> Option<Deed> {
        match *news {
            Journey::Gift(ref gift) if !self.all.iter().any(|(g, _)| g.id == gift.id) => {
                self.all.push((gift.clone(), false));
                self.opens.push(ICON);
            }
            Journey::GiftDone(0, id) => {
                if let Some((gift, _)) = self.all.iter_mut().find(|(g, _)| g.id == id) {
                    gift.items.clear();
                }
                if self.all.iter().all(|(g, _)| g.items.is_empty()) {
                    desktop.close(ICON);
                }
            }
            Journey::GiftDone(1, id) => {
                self.all.retain(|(g, _)| g.id != id);
                if self.open == Some(id) {
                    desktop.close(READ);
                }
                // The original leaves the picture.
                if self.all.iter().all(|(g, _)| g.items.is_empty()) {
                    desktop.close(ICON);
                }
            }
            Journey::GiftDone(..) => return Some(Deed::Line("GAME_SMSG_GIFT_SYSTEM_R_RESULT1")),
            _ => {}
        }
        None
    }

    /// The row of the menu (`0x769610`).
    pub fn toggle(&mut self, desktop: &mut Desktop) {
        match desktop.window(MAIL) {
            Some(_) => desktop.close(MAIL),
            None => self.opens.push(MAIL),
        }
    }

    fn chosen(&self, desktop: &mut Desktop) -> Option<usize> {
        match &desktop.window(MAIL)?.control(LIST)?.kind {
            Kind::List(list) if self.tab == GIFTS => {
                Some(list.selected).filter(|&i| i < self.all.len())
            }
            _ => None,
        }
    }

    pub fn command(&mut self, (window, control): Command, desktop: &mut Desktop) -> Option<Deed> {
        match (window, control) {
            (ICON, _) => {
                self.tab = GIFTS;
                self.opens.push(MAIL);
            }
            (MAIL | READ, CLOSE) => desktop.close(window),
            (MAIL, OK) => {
                let i = self.chosen(desktop)?;
                let (gift, read) = &mut self.all[i];
                *read = true;
                self.open = Some(gift.id);
                self.opens.push(READ);
            }
            (MAIL, DELETE) => {
                let (gift, _) = &self.all[self.chosen(desktop)?];
                self.throws = Some(gift.id);
                let (id, key) = match gift.items.is_empty() {
                    true => (EMPTY_BOX, "GAME_GIFT_MSG_DELETE1"),
                    false => (FULL_BOX, "GAME_GIFT_MSG_DELETE0"),
                };
                return Some(Deed::Ask(id, key, String::new()));
            }
            (MAIL, TABS..=0x102) => self.tab = control - TABS,
            (MAIL, HEADS..=0x112) => self.sort(usize::from(control - HEADS)),
            (READ, TAKE) => return self.open.map(|id| Deed::Send(open_gift(id, false))),
            (EMPTY_BOX | FULL_BOX, answer) => {
                desktop.close(window);
                let id = self.throws.take().filter(|_| answer == OK)?;
                if window == EMPTY_BOX {
                    // The original waits for the answer. Lumeris forgets a gift once it is taken and gives none.
                    self.hear(&Journey::GiftDone(1, id), desktop);
                }
                return Some(Deed::Send(open_gift(id, true)));
            }
            _ => {}
        }
        None
    }

    fn sort(&mut self, column: usize) {
        let back = self.order == Some((column, false));
        self.order = Some((column, back));
        self.all.sort_by(|(a, _), (b, _)| {
            let order: Ordering = match column {
                0 => a.sender.cmp(&b.sender),
                1 => a.text.cmp(&b.text),
                _ => a.time.cmp(&b.time),
            };
            if back { order.reverse() } else { order }
        });
    }

    pub fn prepare(
        &mut self,
        desktop: &mut Desktop,
        stock: &mut Stock,
        (tables, texts, loader): (&Tables, &Texts, &Loader),
        painter: &Painter,
    ) {
        for id in std::mem::take(&mut self.opens) {
            // To the front.
            desktop.close(id);
            let window = match id {
                ICON => Window {
                    id,
                    at: (264, 75),
                    size: (32, 22),
                    bare: true,
                    art: vec![Art::Sprite(
                        Sprite(Sheet::MapButtons, [0, 218, 32, 22]),
                        (0, 0),
                    )],
                    // The original wants two clicks.
                    controls: vec![spot(OK, [0, 0, 32, 22], String::new())],
                    ..Default::default()
                },
                MAIL => Window {
                    at: (100, 154),
                    ..frame(
                        desktop,
                        id,
                        (602, 252),
                        texts.get("GAME_MAIL_TITLE"),
                        Some((40, 80)),
                    )
                },
                _ => frame(
                    desktop,
                    id,
                    (428, 200),
                    texts.get("GAME_MAIL_GIFT_TITLE"),
                    None,
                ),
            };
            desktop.open(window);
        }
        let small = &painter.small;
        if let Some(window) = desktop.window(MAIL) {
            self.list(window, texts, painter);
        }
        let gift = self
            .all
            .iter()
            .find(|(g, _)| Some(g.id) == self.open)
            .map(|(g, _)| g);
        let Some((window, gift)) = desktop.window(READ).zip(gift) else {
            return;
        };
        let label = |rect| Sprite(Sheet::Labels, rect);
        let line = |at, line: &str| Art::Text(Font::Small, at, line.to_owned(), BROWN, false);
        let mut art = vec![
            Art::Sprite(label([72, 156, 36, 12]), (9, 27)),
            Art::Sprite(label([216, 156, 24, 12]), (9, 49)),
            line((51, 29), &gift.sender),
        ];
        let lines = hud::wrap(&gift.text, 354, small).into_iter().take(9);
        art.extend(lines.zip(0..).map(|(l, i)| line((51, 53 + 15 * i), &l)));
        window.art = art;
        let slots = (0..10).map(|i| {
            let mut slot = match gift.items.get(i) {
                Some(&(kind, count)) => {
                    let mut item = as_new(kind, tables);
                    item.count = count;
                    stock.slot(&item, true, tables, texts, loader)
                }
                None => Default::default(),
            };
            (slot.item, slot.button) = (None, true);
            slot.frame = Some(Sprite(Sheet::Frames, [104, 0, 36, 36]));
            let x = 48 + 36 * i as i32;
            Control {
                id: 0,
                rect: [x, 115, x + 36, 151],
                kind: Kind::Slot(slot),
            }
        });
        let mut controls: Vec<_> = slots.collect();
        if !gift.items.is_empty() {
            // The last two looks are the plain one: the original has parts of other buttons there.
            let take = Control::button(TAKE, [245, 175, 78, 17], Sheet::Buttons2, (0, 34));
            controls.push(take.looks([0, 1, 2, 0, 0]));
        }
        controls.extend([cross(428), caption(LOCK, 428, 1, false)]);
        window.refill(controls);
    }

    fn list(&self, window: &mut Window, texts: &Texts, painter: &Painter) {
        let small = &painter.small;
        let gifts = self.tab == GIFTS;
        let all = if gifts { &self.all[..] } else { &[] };
        let first = window.scrolled(BAR).min(all.len().saturating_sub(ROWS));
        let selected = match window.control(LIST).map(|c| &c.kind) {
            Some(Kind::List(list)) => list.selected,
            _ => usize::MAX,
        };
        let mut art = Vec::new();
        let word = |x, w| Some(Sprite(Sheet::Load, [x, 12, w, 12]));
        let heads = match self.tab {
            GIFTS => [word(53, 36), word(195, 25), word(124, 25)],
            1 => [word(154, 36), word(94, 25), word(124, 25)],
            _ => [word(53, 36), word(94, 25), word(124, 25)],
        };
        for ((left, right), label) in COLUMNS.into_iter().zip(heads) {
            head(&mut art, [left, 53, right, 71], label);
        }
        window.art = art;
        let mut over = Vec::new();
        for (row, (gift, read)) in all.iter().skip(first).take(ROWS).enumerate() {
            let color = if *read { GREEN } else { BROWN };
            let day = |n| texts.get(&format!("MISC_DAY_{n}")).to_owned();
            let line = gift.text.lines().next().unwrap_or("");
            let time = date(gift.time, day);
            // In the middle of their columns, 20 below the heads (`0x766af0`).
            let y = 73 + 16 * row as i32;
            let cells = [&*gift.sender, small.cut(line, 224), &time];
            over.extend(cells.iter().zip(COLUMNS).map(|(line, (left, right))| {
                let place = [left, y, right - left, 18];
                let line = small.cut(line, place[2] - 8);
                text(painter, place, Font::Small, line, color, At::Middle)
            }));
        }
        window.over = over;
        let mut controls = Vec::new();
        let tabs = [
            Sprite(Sheet::Buttons2, [0, 0, 78, 17]),
            Sprite(Sheet::Buttons2, [78, 0, 78, 17]),
            Sprite(Sheet::Part38, [67, 131, 78, 17]),
        ];
        for (n, sprite) in tabs.into_iter().enumerate() {
            let (x, n) = (78 * n as i32, n as u16);
            controls.push(Control {
                id: TABS + n,
                rect: [x, 30, x + 78, 47],
                kind: Kind::Tab {
                    sprite,
                    selected: n == self.tab,
                },
            });
        }
        let button = |id, x, v| {
            let (u, v) = v;
            Control::button(id, [x, 24, 78, 17], Sheet::Buttons2, (u, v))
        };
        controls.extend([
            // TODO: no mail is written, Lumeris has none; add it with a server that does.
            button(0, 270, (156, 0)).when(false),
            button(0, 360, (0, 85)).when(false),
            button(DELETE, 450, (78, 85)).when(gifts),
        ]);
        for (n, (left, right)) in COLUMNS.into_iter().enumerate() {
            controls.push(spot(HEADS + n as u16, [left, 53, right, 71], String::new()));
        }
        controls.push(Control {
            id: LIST,
            rect: [9, 74, 578, 234],
            kind: Kind::List(List {
                first,
                plain: true,
                ..List::new(vec![String::new(); all.len()], selected)
            }),
        });
        controls.push(Control {
            id: BAR,
            rect: [582, 53, 598, 242],
            kind: Kind::Scroll {
                rows: all.len(),
                view: ROWS,
                first,
            },
        });
        controls.extend([cross(602), caption(LOCK, 602, 1, false)]);
        window.refill(controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_hours() {
        let day = |n: u32| ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"][n as usize].to_owned();
        assert_eq!(date(0, day), "1970/01/01(THU) 00:00:00");
        assert_eq!(date(951_782_400, day), "2000/02/29(TUE) 00:00:00");
        assert_eq!(date(1_798_761_599, day), "2026/12/31(THU) 23:59:59");
    }

    #[test]
    fn a_gift_is_taken_and_thrown_away() {
        let mut desktop = Desktop::default();
        let mut gifts = Gifts::default();
        let gift = |id, sender: &str, items| {
            let sender = sender.to_owned();
            Journey::Gift(Gift {
                id,
                sender,
                items,
                ..Default::default()
            })
        };
        for id in [5, 5, 6] {
            let name = if id == 5 { "B" } else { "A" };
            gifts.hear(&gift(id, name, vec![(10_000_001, 3)]), &mut desktop);
        }
        assert_eq!(gifts.all.len(), 2);
        gifts.command((MAIL, HEADS), &mut desktop);
        assert_eq!(gifts.all[0].0.id, 6);
        gifts.command((MAIL, HEADS), &mut desktop);
        assert_eq!(gifts.all[0].0.id, 5);

        // The first row, twice.
        let list = Kind::List(List::new(vec![String::new(); 2], 0));
        desktop.open(Window {
            id: MAIL,
            controls: vec![Control {
                id: LIST,
                rect: [0; 4],
                kind: list,
            }],
            ..Default::default()
        });
        gifts.command((MAIL, OK), &mut desktop);
        assert!(gifts.all[0].1 && gifts.open == Some(5));
        let sent = gifts.command((READ, TAKE), &mut desktop);
        assert_eq!(sent, Some(Deed::Send(open_gift(5, false))));
        let refused = gifts.hear(&Journey::GiftDone(-1, 5), &mut desktop);
        assert_eq!(refused, Some(Deed::Line("GAME_SMSG_GIFT_SYSTEM_R_RESULT1")));
        let ask = |gifts: &mut Gifts, desktop: &mut Desktop| match gifts
            .command((MAIL, DELETE), desktop)
        {
            Some(Deed::Ask(id, ..)) => id,
            _ => 0,
        };
        assert_eq!(ask(&mut gifts, &mut desktop), FULL_BOX);
        gifts.hear(&Journey::GiftDone(0, 5), &mut desktop);
        assert_eq!(ask(&mut gifts, &mut desktop), EMPTY_BOX);
        assert_eq!(gifts.command((EMPTY_BOX, CLOSE), &mut desktop), None);
        assert_eq!(gifts.command((EMPTY_BOX, OK), &mut desktop), None);
        ask(&mut gifts, &mut desktop);
        let sent = gifts.command((EMPTY_BOX, OK), &mut desktop);
        assert_eq!(sent, Some(Deed::Send(open_gift(5, true))));
        assert_eq!(gifts.all.len(), 1);
        assert_eq!(ask(&mut gifts, &mut desktop), FULL_BOX);
        gifts.command((FULL_BOX, OK), &mut desktop);
        assert_eq!(gifts.all.len(), 1);
        gifts.hear(&Journey::GiftDone(1, 6), &mut desktop);
        assert!(gifts.all.is_empty());
    }
}
