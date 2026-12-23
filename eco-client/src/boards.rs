//! Windows that a script opens: the ranks, the stamps of monsters, and what the airship is made of.
//!
//! From eco.exe: ranks `0x7a6b70`, `0x7a7b70`, `0x7a7800` and `0x7a78d0`, the own one `0x86df10`, stamps `0x692130`,
//! `0x692960`, `0x692f40` and `0x691aa0`, the airship `0x6dcdc0`, `0x6dd1d0`, `0x6dd460`, `0x6df980` and `0x6df9d0`.

use crate::actor::Loader;
use crate::gallery::Picture;
use crate::info::Texts;
use crate::look::Tables;
use crate::stall::scroll;
use crate::stock::{Deed, ITEMS, Shelf, cross};
use crate::text::BROWN;
use crate::ui::{
    Art, At, CLOSE, Control, Desktop, Font, Kind, Painter, Sheet, Slot, Sprite, Window, text,
};
use crate::values::Own;
use eco_assets::tex::Texture;
use eco_protocol::world::{ASK_RANKS, Rank, equip_garden};
use eco_render::ui::TextureId;
use std::array::from_fn;
use std::collections::HashMap;

const RANKS: u16 = 4000;
const STAMPS: u16 = 0x744;
const AIRSHIP: u16 = 0xC26;
pub const WINDOWS: [u16; 3] = [RANKS, STAMPS, AIRSHIP];
/// The two pages of the stamps.
const PAGE: u16 = 1;
const PART: u16 = 0xC27;
const REFRESH: u16 = 1;
const SCROLL: u16 = 2;
const WHITE: u32 = 0xFFFF_FFFF;

/// Left and right of rank, name, level, job and points.
const COLUMNS: [(i32, i32); 5] = [(9, 73), (74, 206), (207, 287), (288, 432), (433, 497)];
/// Where the parts of the airship are in their window, and in `winparts_06` if there is none.
#[rustfmt::skip]
const PARTS: [((i32, i32), (i32, i32)); 8] = [
    ((45, 141), (108, 72)), ((45, 179), (72, 108)), ((45, 103), (0, 108)), ((45, 27), (0, 0)),
    ((64, 65), (36, 36)), ((26, 65), (36, 72)), ((83, 123), (72, 0)), ((7, 123), (72, 36)),
];

/// As in `stamp.csv`: 1000 and more is the big one of a row, and this that of a page.
const ROW: u32 = 1000;
const ALL: u32 = 3000;

/// Something about a new stamp.
#[derive(Debug, PartialEq)]
pub enum Moment {
    /// It comes down.
    Lands { big: bool },
    /// A big one is there: its name and its sound. The last one of a row has none if the page is full with it.
    Is { name: String, sound: Option<u32> },
}

type Shown = Option<(TextureId, (i32, i32))>;

struct Shine {
    page: usize,
    order: u32,
    time: f32,
}

#[derive(Default)]
pub struct Boards {
    ranks: Vec<Rank>,
    /// Of the player, 0 for none.
    rank: Option<i32>,
    /// Where the ranks are to open.
    at: [i32; 2],
    /// The answer is not there yet (`0x7a7070`).
    asked: bool,
    stamps: [[u16; 11]; 2],
    page: usize,
    shines: Vec<Shine>,
    /// By file, None as long as it is loading.
    pictures: HashMap<String, Shown>,
    fresh: Vec<(String, Texture)>,
    airship: [u32; 8],
    /// It is the player's own, who alone may change it.
    pub own: bool,
}

/// How many stamps a row has.
fn columns(page: usize, row: usize) -> usize {
    if (page, row) == (0, 0) { 8 } else { 10 }
}

/// Where a stamp is.
fn stamp(page: usize, order: u32) -> [i32; 4] {
    let block = |row: i32| (239 * (row / 5), row % 5);
    let (x, y, size) = match (page, order) {
        (_, ALL) => (499, 320, 140),
        (0, ROW) => (365, 439, 48),
        (_, ROW) => (395, 439, 48),
        (_, ROW..) => {
            let (x, k) = block((order - ROW) as i32 - 1);
            (x + 189, 66 + 78 * k, 48)
        }
        (page, order) => {
            let (row, i) = ((order / 10) as i32, (order % 10) as i32);
            if row == 0 {
                (if page == 0 { 82 } else { 49 } + 33 * i, 449, 32)
            } else {
                let (x, k) = block(row - 1);
                (x + 12 + 33 * (i % 5), 48 + 79 * k + 33 * (i / 5), 32)
            }
        }
    };
    [x, y, x + size, y + size]
}

fn name(page: usize, order: u32, texts: &Texts) -> &str {
    match order {
        ALL => texts.get("GAME_MONSTERSTAMP_ALLSTAMP"),
        ROW => texts.get("GAME_MONSTERSTAMP_SP"),
        _ => {
            let letter = char::from(b'A' + (order - ROW - 1).min(25) as u8);
            texts.get(&format!("GAME_MONSTERSTAMP_{page}_{letter}"))
        }
    }
}

/// How large a new stamp is and how much of it is seen, for the two that move.
fn shine(time: f32) -> [Option<(f32, f32)>; 2] {
    let falls = (time <= 1.0).then(|| {
        let seen = (time / 0.5).min(1.0).min((1.0 - time) / 0.4);
        (3.0 - 2.0 * (time / 0.6).min(1.0), seen)
    });
    let part = (time - 0.5) / 0.5;
    let grows = (0.0..=1.0)
        .contains(&part)
        .then_some((1.0 + 0.4 * part, 1.0 - part));
    [falls, grows]
}

/// Which part of the airship an item is.
fn place(kind: u32, tables: &Tables) -> Option<u8> {
    Some(match tables.items.get(&kind)?.class {
        0x19 => 2,
        0x1A => 0,
        0x1B | 0x22 => 1,
        0x1C | 0x1D => 3,
        0x1E => 4,
        0x1F => 5,
        0x20 => 6,
        0x21 => 7,
        _ => return None,
    })
}

fn centred(desktop: &Desktop, (w, h): (i32, i32)) -> (i32, i32) {
    ((desktop.size.0 - w) / 2, (desktop.size.1 - h) / 2)
}

impl Boards {
    pub fn open_ranks(&mut self, ranks: Vec<Rank>, desktop: &mut Desktop, texts: &Texts) {
        self.ranks = ranks;
        self.asked = false;
        if desktop.window(RANKS).is_some() {
            return;
        }
        let size = (520, 290);
        let (x, y) = centred(desktop, size);
        let [left, top] = std::mem::replace(&mut self.at, [-1; 2]);
        desktop.open(Window {
            id: RANKS,
            at: (
                if left >= 0 { left } else { x },
                if top >= 0 { top } else { y },
            ),
            size,
            title: Some(texts.get("GAME_PVPRANKING_TITLE").to_owned()),
            // `0x7a67e0`
            limits: Some([size.0, size.0, 134, size.1]),
            ..Default::default()
        });
    }

    /// Where the ranks open once they are here.
    pub fn put_ranks(&mut self, at: [i32; 2]) {
        (self.at, self.asked) = (at, false);
    }

    /// Lines for the player and whether it has come among the best, for its rank.
    pub fn ranked(&mut self, rank: i32, texts: &Texts) -> (Vec<String>, bool) {
        let best = |rank: i32| (1..=10).contains(&rank);
        let line = |key: &str| {
            let text = texts.get(&format!("GAME_FIELDCHAMP_{key}"));
            text.replace("%2d", &format!("{rank:2}"))
        };
        match self.rank.replace(rank) {
            Some(old) if old != rank && best(old) => {
                let mut lines = vec![match rank {
                    0 => line("OUTOFRANKDOWN"),
                    _ if best(rank) && rank < old => line("RANKUP"),
                    _ => line("RANKDOWN"),
                }];
                lines.extend((!best(rank)).then(|| line("LOSTCHAMP")));
                (lines, false)
            }
            Some(old) if old != rank && best(rank) => {
                (vec![line("RANKIN"), line("GETCHAMP")], true)
            }
            _ => (Vec::new(), false),
        }
    }

    /// TODO: the client can switch the stamps off, with a bit nobody has traced; add it once a server uses it.
    /// Whether it was closed.
    pub fn open_stamps(&mut self, desktop: &mut Desktop, texts: &Texts) -> bool {
        if desktop.window(STAMPS).is_some() {
            desktop.show(STAMPS);
            return false;
        }
        let size = (640, 497);
        desktop.open(Window {
            id: STAMPS,
            at: centred(desktop, size),
            size,
            title: Some(texts.get("GAME_MONSTERSTAMP_WND").to_owned()),
            ..Default::default()
        });
        true
    }

    pub fn open_airship(&mut self, desktop: &mut Desktop, texts: &Texts) {
        let size = (128, 222);
        desktop.open(Window {
            id: AIRSHIP,
            plain: true,
            at: centred(desktop, size),
            size,
            title: Some(texts.get("GAME_FLYGARDEN_EQUIP_WND").to_owned()),
            ..Default::default()
        });
    }

    pub fn close(&mut self, kind: u32, desktop: &mut Desktop) {
        desktop.close(match kind {
            0x17 => RANKS,
            0x14 => STAMPS,
            _ => AIRSHIP,
        });
    }

    pub fn have(&mut self, page: u32, rows: &[u16]) {
        if let Some(own) = self.stamps.get_mut(page as usize) {
            own.iter_mut().zip(rows).for_each(|(own, row)| *own = *row);
        }
    }

    /// A new one. False if there is no such stamp: the client looks at nothing here and writes beside its table.
    pub fn stamped(&mut self, page: u32, row: u8, column: u8) -> bool {
        let (page, at) = (page as usize, usize::from(row));
        if page > 1 || at > 10 || usize::from(column) >= columns(page, at) {
            return false;
        }
        self.stamps[page][at] |= 1 << column;
        self.page = page;
        // Those that it completes come with it, all at once (`0x691630`).
        let orders = [
            u32::from(row) * 10 + u32::from(column),
            ROW + u32::from(row),
            ALL,
        ];
        self.shines
            .retain(|one| one.page != page || !orders.contains(&one.order));
        let new = orders.map(|order| self.has(page, order).then_some(order));
        let time = 0.0;
        let new = new.into_iter().flatten();
        self.shines
            .extend(new.map(|order| Shine { page, order, time }));
        true
    }

    fn full(&self, page: usize, row: usize) -> bool {
        let all = (1 << columns(page, row)) - 1;
        self.stamps[page][row] & all == all
    }

    fn has(&self, page: usize, order: u32) -> bool {
        match order {
            ALL => (0..11).all(|row| self.full(page, row)),
            ROW.. => self.full(page, (order - ROW) as usize),
            _ => self.stamps[page][(order / 10) as usize] >> (order % 10) & 1 != 0,
        }
    }

    /// The new stamps go on.
    pub fn update(&mut self, dt: f32, texts: &Texts) -> Vec<Moment> {
        let mut moments = Vec::new();
        for mut one in std::mem::take(&mut self.shines) {
            let (page, order, before) = (one.page, one.order, one.time);
            one.time += dt;
            if before <= 0.48 && one.time > 0.48 {
                moments.push(Moment::Lands { big: order >= ROW });
            }
            if one.time <= 1.0 {
                self.shines.push(one);
            } else if order >= ROW {
                moments.push(Moment::Is {
                    name: name(page, order, texts).to_owned(),
                    sound: match order {
                        ALL => Some(4011),
                        _ => (!self.has(page, ALL)).then_some(4003),
                    },
                });
            }
        }
        moments
    }

    pub fn build(&mut self, item: u32, place: u32) {
        if let Some(part) = self.airship.get_mut(place as usize) {
            *part = item;
        }
    }

    /// Another map, where there is another airship.
    pub fn leave(&mut self) {
        self.airship = Default::default();
    }

    pub fn loaded(&mut self, which: &Picture, picture: &mut Option<Texture>) {
        if let Picture::Stamp(file) = which {
            self.fresh.extend(picture.take().map(|p| (file.clone(), p)));
        }
    }

    /// Gives a packet for the login server.
    pub fn command(
        &mut self,
        (window, control): (u16, u16),
        desktop: &mut Desktop,
    ) -> Option<Vec<u8>> {
        match (window, control) {
            (RANKS, REFRESH) => {
                return (!std::mem::replace(&mut self.asked, true)).then(|| ASK_RANKS.to_vec());
            }
            (_, CLOSE) => desktop.close(window),
            (STAMPS, PAGE..=2) => self.page = usize::from(control - PAGE),
            _ => {}
        }
        None
    }

    /// Parts of the airship come from the bag and go back there. An item knows its place itself.
    pub fn mouse(&mut self, desktop: &mut Desktop, shelf: &Shelf) -> Option<Deed> {
        let twice = desktop.twice.take_if(|(window, _)| *window == AIRSHIP);
        let to = |d: &crate::ui::Drop| d.to.map(|(window, _)| window);
        let drop = desktop
            .dropped
            .take_if(|d| d.from == AIRSHIP || d.from == ITEMS && to(d) == Some(AIRSHIP));
        let off = |kind| Some(Deed::Send(equip_garden(None, place(kind, shelf.tables)?)));
        match (twice, drop) {
            _ if !self.own => None,
            (Some((_, kind)), _) => off(kind),
            (None, Some(d)) if d.from == ITEMS => {
                let place = place(shelf.bag.get(d.item)?.kind, shelf.tables)?;
                Some(Deed::Send(equip_garden(Some(d.item), place)))
            }
            (None, Some(d)) if to(&d) == Some(ITEMS) => off(d.item),
            _ => None,
        }
    }

    fn picture(&mut self, file: String, loader: &Loader) -> Shown {
        if let Some(picture) = self.pictures.get(&file) {
            return *picture;
        }
        loader.picture(Picture::Stamp(file.clone()));
        self.pictures.insert(file, None);
        None
    }

    pub fn prepare(
        &mut self,
        own: &Own,
        desktop: &mut Desktop,
        shelf: &mut Shelf,
        painter: &mut Painter,
    ) {
        for (file, picture) in std::mem::take(&mut self.fresh) {
            let size = (picture.width as i32, picture.height as i32);
            let id = painter.ui.add(&picture);
            self.pictures.insert(file, Some((id, size)));
        }
        if let Some(window) = desktop.window(RANKS) {
            self.fill_ranks((own, shelf.wearer.race), window, shelf.texts, painter);
        }
        if let Some(window) = desktop.window(STAMPS) {
            self.fill_stamps(window, shelf);
        }
        if let Some(window) = desktop.window(AIRSHIP) {
            self.fill_airship(window, shelf);
        }
    }

    fn fill_ranks(
        &self,
        (own, race): (&Own, u32),
        window: &mut Window,
        texts: &Texts,
        painter: &Painter,
    ) {
        const HEADS: [[i32; 4]; 5] = [
            [107, 60, 23, 12],
            [0, 0, 25, 12],
            [182, 0, 47, 12],
            [60, 0, 26, 12],
            [135, 60, 20, 12],
        ];
        let height = window.size.1;
        let mut art = Vec::new();
        for ((left, right), head) in COLUMNS.into_iter().zip(HEADS) {
            let button = |u, w| Sprite(Sheet::Buttons, [224 + u, 0, w, 19]);
            let middle = [left + 2, 40, right - 2, 59];
            art.push(Art::Sprite(button(0, 2), (left, 40)));
            art.push(Art::Stretch(button(2, 2), middle));
            art.push(Art::Sprite(button(4, 2), (right - 2, 40)));
            let at = ((left + right - head[2]) / 2, 43);
            art.push(Art::Sprite(Sprite(Sheet::Load, head), at));
            art.push(Art::Light([left, 58, right, height - 30]));
            art.push(Art::Light([left, height - 27, right, height - 4]));
        }
        let mut row = |y: i32, texts: [String; 5]| {
            for ((left, right), line) in COLUMNS.into_iter().zip(texts) {
                let place = [left, y, right - left, 18];
                let line = painter.small.cut(&line, place[2] - 8);
                art.push(text(painter, place, Font::Small, line, BROWN, At::Middle));
            }
        };
        let levels = |race: u32, level: u32, job: u32| match race {
            3 => format!("{level}/-"),
            _ => format!("{level}/{job}"),
        };
        let all = self.ranks.len().min(10);
        // `0x7a75a0`
        let view = ((height - 130) / 20 + 2) as usize;
        let first = window.scrolled(SCROLL).min(all.saturating_sub(view));
        let ranks = self.ranks[..all].iter().skip(first).take(view);
        for (y, one) in (60..).step_by(20).zip(ranks.clone()) {
            let texts = [
                one.rank.to_string(),
                one.name.clone(),
                levels(one.race.into(), one.level.into(), one.job_level.into()),
                texts.job(one.job.into()),
                one.points.to_string(),
            ];
            row(y, texts);
        }
        let mine = self.rank.filter(|rank| (1..=10).contains(rank));
        let outside = || texts.get("GAME_PVPRANKING_OUTOFRANK").to_owned();
        let listed = self.ranks.iter().find(|one| one.name == own.name);
        let job_level = own.job_level();
        let last = [
            mine.map_or_else(outside, |rank| rank.to_string()),
            own.name.clone(),
            levels(race, own.levels.level, job_level),
            texts.job(own.job as i32),
            // The server tells nobody else's, and not that of the player either.
            listed.map_or_else(String::new, |one| one.points.to_string()),
        ];
        row(height - 23, last);
        let mark = |first| Sprite(Sheet::Part20, [if first { 130 } else { 156 }, 176, 26, 12]);
        for (y, one) in (62..).step_by(20).zip(ranks).filter(|(_, r)| r.rank < 11) {
            art.push(Art::Sprite(mark(one.rank == 1), (10, y)));
        }
        if let Some(rank) = mine {
            art.push(Art::Sprite(mark(rank == 1), (10, height - 18)));
        }
        window.art = art;
        let w = window.size.0;
        window.controls = vec![Control::button(
            REFRESH,
            [w - 83, 18, 56, 17],
            Sheet::Screenshot,
            (0, 0),
        )];
        let bar = [w - 20, 40, w - 4, height - 30];
        window.controls.push(scroll(SCROLL, bar, all, view, first));
        window.controls.push(cross(w));
    }

    fn fill_stamps(&mut self, window: &mut Window, shelf: &Shelf) {
        let (tables, texts, loader) = (shelf.tables, shelf.texts, shelf.loader);
        let page = self.page;
        let file = ["background.tga", "background2.tga"][page];
        let whole = |(id, (w, h)), to, tint| Art::Picture(id, to, [0, 0, w, h], tint);
        window.art.clear();
        if let Some((id, (w, h))) = self.picture(file.to_owned(), loader) {
            let to = [0, 16, w, 16 + h];
            window.art.push(whole((id, (w, h)), to, WHITE));
        }
        // Which of its three looks a page has when is a guess from the pictures.
        window.controls = vec![cross(640)];
        window.controls.extend((0..2).map(|i| {
            let looks = if i == page {
                [0; 5]
            } else {
                [20, 10, 20, 10, 20]
            };
            let (x, v) = (1 + 84 * i as i32, 203 + 23 * i as i32);
            let id = PAGE + i as u16;
            Control::button(id, [x, 19, 84, 23], Sheet::Part43, (0, v)).looks(looks)
        }));
        let small = (0..11).flat_map(|row| (0..columns(page, row)).map(move |i| row * 10 + i));
        let orders = small.map(|order| order as u32).chain(ROW..=ROW + 10);
        window.over.clear();
        for order in orders.chain([ALL]) {
            let Some(&[icon, item]) = tables.stamps.get(&(page as u32, order)) else {
                continue;
            };
            let to = stamp(page, order);
            let tip = match order {
                ROW.. => name(page, order, texts).to_owned(),
                _ => tables.items.get(&item).map_or("", |i| &i.name).to_owned(),
            };
            window.controls.push(Control {
                id: 0,
                rect: to,
                kind: Kind::Tip(tip),
            });
            if !self.has(page, order) {
                continue;
            }
            let Some(picture) = self.picture(format!("{icon}stamp.tga"), loader) else {
                continue;
            };
            let new = |one: &&Shine| (one.page, one.order) == (page, order);
            let Some(one) = self.shines.iter().find(new) else {
                window.art.push(whole(picture, to, WHITE));
                continue;
            };
            for (size, seen) in shine(one.time).into_iter().flatten() {
                let half = ((to[2] - to[0]) as f32 * size / 2.0) as i32;
                let (x, y) = ((to[0] + to[2]) / 2, (to[1] + to[3]) / 2);
                let to = [x - half, y - half, x + half, y + half];
                let tint = ((seen * 255.0) as u32) << 24 | 0xFF_FFFF;
                let (id, (w, h)) = picture;
                window.over.push(Art::Glow(id, to, [0, 0, w, h], tint));
            }
        }
    }

    fn fill_airship(&self, window: &mut Window, shelf: &mut Shelf) {
        let controls = from_fn::<_, 8, _>(|i| {
            let ((x, y), (u, v)) = PARTS[i];
            let kind = self.airship[i];
            let row = shelf.tables.items.get(&kind).filter(|_| kind > 0);
            let picture = row.and_then(|_| {
                let picture = shelf.stock.picture(kind, shelf.tables, shelf.loader);
                picture.map(|(id, size)| (id, size, WHITE))
            });
            Control {
                id: PART + i as u16,
                rect: [x, y, x + 36, y + 36],
                kind: Kind::Slot(Slot {
                    frame: Some(Sprite(Sheet::Part06, [u, v, 36, 36])),
                    item: row.map(|_| kind),
                    picture,
                    count: 1,
                    tip: row.map_or(String::new(), |row| row.name.clone()),
                    ..Default::default()
                }),
            }
        });
        window.controls = controls.into();
        window.controls.push(cross(128));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn stamps_fill_a_row_and_a_page() {
        let texts = Texts::open(Path::new("../../data")).unwrap();
        let mut boards = Boards::default();
        let all = [u16::MAX; 11];
        boards.have(0, &all);
        boards.stamps[0][1] = 0x3FF & !(1 << 4);
        assert!(boards.has(0, ROW) && !boards.has(0, ROW + 1) && !boards.has(0, ALL));
        // Rows of the second page as this server counts them, and one that row 0 does not have.
        assert!(!boards.stamped(1, 11, 0) && !boards.stamped(0, 0, 8) && !boards.stamped(2, 0, 0));
        assert!(boards.stamped(0, 1, 4));
        let is = |name: &str, sound| Moment::Is {
            name: name.into(),
            sound,
        };
        let lands = |big| Moment::Lands { big };
        assert_eq!(
            boards.update(0.5, &texts),
            [lands(false), lands(true), lands(true)]
        );
        let there = [is("Pururu Stamp", None), is("All Stamps", Some(4011))];
        assert_eq!(boards.update(0.6, &texts), there);
        boards.stamps[0][2] = 0;
        boards.stamped(0, 1, 4);
        assert_eq!(boards.update(0.5, &texts), [lands(false), lands(true)]);
        let there = [is("Pururu Stamp", Some(4003))];
        assert_eq!(boards.update(0.6, &texts), there);
        assert_eq!(stamp(0, 14), [144, 48, 176, 80]);
        assert_eq!(stamp(1, 65), [251, 81, 283, 113]);
        assert_eq!(stamp(1, ROW + 10), [428, 378, 476, 426]);
        assert_eq!(shine(0.3)[1], None);
        assert_eq!(shine(1.0), [Some((1.0, 0.0)), Some((1.4, 0.0))]);
    }

    #[test]
    fn ranks_change() {
        let texts = Texts::open(Path::new("../../data")).unwrap();
        let mut boards = Boards::default();
        // The first one is only what it is.
        assert!(boards.ranked(12, &texts).0.is_empty());
        assert!(boards.ranked(3, &texts).1);
        let (lines, best) = boards.ranked(2, &texts);
        assert_eq!(
            (&*lines[0], best),
            ("Ranking position has risen to  2", false)
        );
        assert_eq!(boards.ranked(0, &texts).0[0], "Out of Ranking");
        // Asked once until the answer comes.
        let mut desktop = Desktop::default();
        desktop.resize((1024, 768));
        let mut ask = |boards: &mut Boards| boards.command((RANKS, REFRESH), &mut desktop);
        assert_eq!(ask(&mut boards), Some(ASK_RANKS.to_vec()));
        assert_eq!(ask(&mut boards), None);
        boards.open_ranks(Vec::new(), &mut Desktop::default(), &texts);
        assert!(ask(&mut boards).is_some());
    }

    #[test]
    fn parts_know_their_place() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let first = |class| {
            let mut items = tables.items.iter();
            *items.find(|(_, row)| row.class == class).unwrap().0
        };
        assert_eq!(place(first(0x19), &tables), Some(2));
        assert_eq!(place(first(0x22), &tables), Some(1));
        assert_eq!(place(first(1), &tables), None);
    }
}
