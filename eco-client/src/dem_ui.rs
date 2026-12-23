//! Two windows of the script that rebuilds a DEM: its parts, and its cost limit. And what the other two share with them.
//!
//! From eco.exe: parts `0x69f780`, `0x6a1110`, `0x6a2a00`, `0x6a2ea0`, `0x6a3510`, `0x6a3950` and `0x69fbd0`, cost limit `0x69f6c0`,
//! `0x6a0580`, `0x6a2c00`, `0x6a3c00` and `0x815cc0`, the answer `0x8469d0`, the figure `0x6a3350`.
//!
//! TODO: without the effects of a second after a good answer (`0x6a36d0`), add them once windows can show effects.

use crate::actor::{Body, Loader};
use crate::doll::ZOOM;
use crate::figure::{Canvas, Figure};
use crate::gallery::Picture;
use crate::info::Texts;
use crate::look::{self, LEVEL, Tables};
use crate::machine::PLACES;
use crate::stock::{Deed, Purpose, Shelf, Stock};
use crate::text::Text;
use crate::ui::{
    Art, At, CLOSE, Command, Control, Desktop, Font, Kind, Painter, Sheet, Slot, Sprite, Window,
    caption, text,
};
use crate::values::Own;
use crate::values::Values;
use eco_assets::map::Map;
use eco_assets::tex::Texture;
use eco_protocol::dem::{self as wire, Dem};
use eco_protocol::item::{IDENTIFIED, Item, TRANSFORMED, WORN};
use eco_render::Renderer;
use eco_render::ui::TextureId;
use std::collections::HashMap;

pub const PARTS: u16 = 0x1784;
pub const COST_LIMIT: u16 = 0x17D4;

const LEFT: u16 = 0x1785;
const RIGHT: u16 = 0x1786;
const SCROLL: u16 = 0x1787;
const NOTHING: u16 = 0x1788;
pub const UP: u16 = 0x1789;
pub const DOWN: u16 = 0x178A;
/// The list of all categories.
pub const LIST: u16 = 0x178B;
const ROW: u16 = 0x1790;
const RAISE: u16 = 0x17D5;

pub const SIZE: (i32, i32) = (640, 444);
const FIGURE: [i32; 4] = [22, 38, 273, 428];
const ROWS: usize = 3;
const STEP: i32 = 59;
/// Seconds until more EP can be put in after the last ones.
const REST: f32 = 1.0;
/// Seconds after which an answer is not waited for any more. The original waits without an end.
const PATIENCE: f32 = 5.0;

const WHITE: u32 = 0xFFFF_FFFF;
const RED: u32 = 0xFFFF_0000;

/// Types of the items in each category: head, body, arm, leg, back and set. And the place of it.
const CATEGORIES: [(std::ops::RangeInclusive<u8>, usize); 6] = [
    (0x7E..=0x7E, 0),
    (0x7F..=0x7F, 1),
    (0x76..=0x79, 4),
    (0x80..=0x80, 2),
    (0x81..=0x81, 3),
    (0x7A..=0x7D, 4),
];
/// Of [`Item::values`], in the order that the window shows them. The two of [`Item::carry`] are below 0.
const VALUES: [i32; 28] = [
    12, 13, 14, 15, 16, 17, 24, 25, 26, 27, 18, 19, 20, 21, 22, 23, -1, -2, 11, 8, 10, 9, 0, 3, 5,
    2, 4, 1,
];

type Shown = Option<(TextureId, (i32, i32))>;

/// The pictures behind the windows.
#[derive(Default)]
pub struct Backs {
    fresh: Vec<(String, Texture)>,
    pictures: HashMap<String, Shown>,
}

impl Backs {
    pub fn loaded(&mut self, which: &Picture, picture: &mut Option<Texture>) {
        if let Picture::File(file) = which
            && self.pictures.contains_key(file)
        {
            self.fresh.extend(picture.take().map(|p| (file.clone(), p)));
        }
    }

    pub fn art(
        &mut self,
        name: &str,
        at: (i32, i32),
        loader: &Loader,
        painter: &mut Painter,
    ) -> Option<Art> {
        for (file, picture) in self.fresh.drain(..) {
            let size = (picture.width as i32, picture.height as i32);
            let id = painter.ui.add(&picture);
            self.pictures.insert(file, Some((id, size)));
        }
        let file = format!("interface/dem/winbg_{name}.bmp");
        let shown = self.pictures.entry(file).or_insert_with_key(|file| {
            loader.picture(Picture::File(file.clone()));
            None
        });
        let (id, (w, h)) = (*shown)?;
        // The first rows of one are above its window's inside.
        let to = [at.0, at.1, at.0 + w, at.1 + h];
        Some(Art::Picture(id, to, [0, 0, w, h], WHITE))
    }
}

/// Opens one of the four windows, in the middle.
pub fn open(id: u16, title: &str, desktop: &mut Desktop, texts: &Texts) {
    let (w, h) = desktop.size;
    desktop.open(Window {
        id,
        at: ((w - SIZE.0) / 2, (h - SIZE.1) / 2),
        size: SIZE,
        title: Some(texts.get(title).to_owned()),
        ..Default::default()
    });
}

/// The arrows for the next category and the last one, and the button for all of them.
pub fn chooser((x, y): (i32, i32), (list_x, list_y): (i32, i32)) -> [Control; 3] {
    let arrow = |id, y, u| {
        Control::button(id, [x, y, 18, 13], Sheet::World01, (u, 48)).looks([0, 1, 0, 2, 0])
    };
    [
        arrow(UP, y, 100),
        arrow(DOWN, y + 14, 118),
        Control::button(LIST, [list_x, list_y, 18, 19], Sheet::World01, (0, 112)).across(),
    ]
}

/// The category before or after this one, which go round.
pub fn turn(now: usize, up: bool, count: usize) -> usize {
    let count = count.max(1);
    (now + if up { count - 1 } else { 1 }) % count
}

/// A machine body whose parts are those of a creature is looked at from further away (`0x8fe3f0`).
fn camera(large: bool) -> (f32, f32, f32) {
    // Height, pitch and distance for the place (0, 80, -120), or (0, 80, 30), of camera 9.
    match large {
        true => (58.8, 0.1745, 331.9),
        false => (85.3, 0.1745, 179.5),
    }
}

/// How the parts are together.
fn sums(parts: &[&Item]) -> [i32; 28] {
    VALUES.map(|field| {
        let of = |item: &&Item| match usize::try_from(field) {
            Ok(i) => item.values.get(i).copied().unwrap_or(0).into(),
            // In tenths.
            Err(_) => i32::from(item.carry[(-field - 1) as usize]) / 10,
        };
        parts.iter().map(of).sum()
    })
}

/// The level that a part needs: the higher one of the item and of what is mixed into it.
fn level(item: &Item, tables: &Tables) -> i32 {
    let of = |kind| tables.items.get(&kind).map_or(0, |r| r.column(LEVEL));
    match of(item.look) {
        mixed if mixed > of(item.kind) => mixed.min(110),
        _ => of(item.kind),
    }
}

#[derive(Default)]
pub struct DemUi {
    pub backs: Backs,
    figure: Option<Figure>,
    canvas: Canvas,
    large: bool,
    category: usize,
    /// EP that are in, and that are still needed for more.
    ep: [i32; 2],
    waits: Option<f32>,
    rests: f32,
}

impl DemUi {
    /// What the player reads about it.
    pub fn hear(&mut self, news: &Dem, desktop: &mut Desktop, texts: &Texts) -> Option<String> {
        match news {
            Dem::Parts => {
                self.figure = None;
                open(PARTS, "GAME_DEMCUSTOM_WNDCAPTION", desktop, texts);
            }
            Dem::CostLimit(ep) => {
                (self.figure, self.waits, self.ep) = (None, None, *ep);
                open(COST_LIMIT, "GAME_DEMCOST_TITLE", desktop, texts);
            }
            Dem::CostLimitIs { result, ep, .. } => {
                let asked = self.waits.take().is_some();
                match -i32::from(*result) {
                    0 => {
                        self.ep = *ep;
                        // Lumeris sends it a second time, with everything about the character.
                        if asked {
                            self.rests = REST;
                        }
                    }
                    n @ 1..=4 => {
                        let key = format!("GAME_DEMCOST_ERROR_{}", n - 1);
                        return Some(texts.get(&key).to_owned());
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        None
    }

    /// The server is told, for a script waits.
    pub fn close(&mut self, desktop: &mut Desktop) -> Vec<Deed> {
        self.figure = None;
        let windows = [
            (PARTS, wire::PARTS_CLOSED),
            (COST_LIMIT, wire::COST_LIMIT_CLOSED),
        ];
        let open = windows.into_iter().filter(|w| desktop.take(w.0).is_some());
        open.map(|(_, packet)| Deed::Send(packet.to_vec()))
            .collect()
    }

    pub fn choose(&mut self, row: u32, desktop: &mut Desktop) {
        self.category = (row as usize).min(CATEGORIES.len() - 1);
        self.to_top(desktop);
    }

    fn to_top(&self, desktop: &mut Desktop) {
        let bar = desktop.window(PARTS).and_then(|w| w.control(SCROLL));
        if let Some(Kind::Scroll { first, .. }) = bar.map(|c| &mut c.kind) {
            *first = 0;
        }
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        own: &Own,
        desktop: &mut Desktop,
        stock: &mut Stock,
        shelf: (&crate::bag::Bag, &Tables, &Texts, &Text),
    ) -> Vec<Deed> {
        let (bag, tables, texts, text) = shelf;
        match (window, control) {
            (_, CLOSE) => return self.close(desktop),
            (PARTS, UP | DOWN) => {
                self.category = turn(self.category, control == UP, CATEGORIES.len());
                self.to_top(desktop);
            }
            (PARTS, NOTHING) => {
                let worn = bag.worn(PLACES[CATEGORIES[self.category].1]);
                let part = worn.map(|i| Deed::Send(wire::part(i.id, false)));
                return part.into_iter().collect();
            }
            (COST_LIMIT, RAISE) => {
                let most = own.points[3].min(9999) as u16;
                let many = (0, 0, most, Purpose::CostLimit);
                stock.ask_how_many(many, desktop, tables, texts, text);
            }
            _ => {}
        }
        Vec::new()
    }

    /// Puts EP in.
    pub fn raise(&mut self, ep: u16, desktop: &mut Desktop) -> Option<Deed> {
        desktop.window(COST_LIMIT)?;
        self.waits = Some(0.0);
        Some(Deed::Send(wire::raise_cost_limit(ep)))
    }

    /// Wherever the mouse is in the window, the wheel moves the list (`0x6a30fa`).
    pub fn wheel(&mut self, up: f32, desktop: &mut Desktop) {
        let over = desktop.under().is_some_and(|(id, _)| id == PARTS);
        let active = desktop.active() == Some(PARTS);
        let y = desktop.cursor.1;
        if let Some(window) = desktop.window(PARTS).filter(|_| over) {
            let top = window.at.1;
            if let Some(bar) = window.control(SCROLL) {
                // Beside the bar it does so by itself.
                let beside = (bar.rect[1]..bar.rect[3]).contains(&(y - top));
                if !(active && beside) {
                    bar.scroll(-up as isize);
                }
            }
        }
    }

    pub fn figure(&mut self) -> Option<&mut Figure> {
        self.figure.as_mut()
    }

    pub fn update(
        &mut self,
        dt: f32,
        body: impl FnOnce() -> (Body, u32),
        map: &Map,
        desktop: &mut Desktop,
        (tables, loader): (&Tables, &mut Loader),
    ) {
        self.rests = (self.rests - dt).max(0.0);
        self.waits = self.waits.map(|t| t + dt).filter(|t| *t < PATIENCE);
        if desktop.window(PARTS).is_none() && desktop.window(COST_LIMIT).is_none() {
            self.figure = None;
            return;
        }
        let [left, top, right, bottom] = FIGURE;
        let figure = self
            .figure
            .get_or_insert_with(|| Figure::new((right - left, bottom - top), ZOOM));
        figure.view.spin(match desktop.pressed() {
            Some((PARTS, LEFT)) => 2.0 * dt,
            Some((PARTS, RIGHT)) => -2.0 * dt,
            _ => 0.0,
        });
        let (body, set) = body();
        if let Body::Person(look, outfit) = &body {
            let parts = tables.wear(look, &outfit.pictures);
            let name = &parts.body[0];
            self.large = !name.is_empty() && name.find('_').is_none_or(|at| at > 2);
        }
        figure.actor.set = set;
        figure.actor.idle = Some(tables.act(set, look::STAND));
        figure.update(dt, body, map, tables, loader);
    }

    pub fn draw(&mut self, renderer: &Renderer, painter: &mut Painter) {
        if let Some(figure) = &mut self.figure {
            figure.draw(camera(self.large), &mut self.canvas, renderer, painter);
        }
    }

    pub fn prepare(
        &mut self,
        (own, values): (&Own, &Values),
        most: [u32; 2],
        desktop: &mut Desktop,
        shelf: &mut Shelf,
        painter: &mut Painter,
    ) {
        for (id, name) in [(PARTS, "parts_setup"), (COST_LIMIT, "costlimit")] {
            let Some(window) = desktop.window(id) else {
                continue;
            };
            let mut art: Vec<_> = self
                .backs
                .art(name, (1, 16), shelf.loader, painter)
                .into_iter()
                .collect();
            let figure = self.figure.as_ref();
            art.extend(figure.and_then(|f| f.art(&self.canvas, FIGURE)));
            let mut controls = vec![caption(CLOSE, SIZE.0, 0, false)];
            match id {
                PARTS => self.parts(window, &mut art, &mut controls, shelf, painter),
                _ => {
                    let own = (own, values, most);
                    self.cost_limit(own, &mut art, &mut controls, shelf.texts, painter);
                }
            }
            window.art = art;
            window.refill(controls);
        }
    }

    fn parts(
        &self,
        window: &mut Window,
        art: &mut Vec<Art>,
        controls: &mut Vec<Control>,
        shelf: &mut Shelf,
        painter: &Painter,
    ) {
        let (bag, tables, texts) = (shelf.bag, shelf.tables, shelf.texts);
        let class = |item: &Item| tables.items.get(&item.kind).map_or(0, |r| r.class);
        let (types, place) = &CATEGORIES[self.category];
        let mine = bag.items.iter().filter(|i| {
            i.place < WORN
                && i.flags & (IDENTIFIED | TRANSFORMED) == IDENTIFIED
                && types.contains(&class(i))
        });
        let mine: Vec<_> = mine.collect();
        let rows = mine.len() + 1;
        let first = window.scrolled(SCROLL).min(rows.saturating_sub(ROWS));
        let button = |id, x, u| Control::button(id, [x, 392, 21, 22], Sheet::Part06, (u, 51));
        controls.extend([button(LEFT, 37, 165), button(RIGHT, 237, 207)]);
        controls.extend(chooser((405, 43), (594, 47)));
        controls.push(Control {
            id: SCROLL,
            rect: [592, 85, 608, 256],
            kind: Kind::Scroll {
                rows,
                view: ROWS,
                first,
            },
        });
        let write = |at, line: String, font, color, to| text(painter, at, font, line, color, to);
        let name = texts.get(&format!("GAME_PARTSSWITCH_{}", self.category));
        art.push(write(
            [431, 46, 80, 20],
            name.into(),
            Font::Small,
            WHITE,
            At::Left,
        ));
        for n in 0..ROWS {
            let down = STEP * n as i32;
            let place_of = [306, 93 + down, 342, 129 + down];
            let title = [351, 91 + down, 224, 20];
            let item = match (first + n).checked_sub(1) {
                None => {
                    let worn = bag.worn(PLACES[*place]);
                    // An arm and a set are in the same place.
                    let on = worn.is_some_and(|i| types.contains(&class(i)));
                    let at = [306, 93 + down, 36, 36];
                    let button = Control::button(NOTHING, at, Sheet::Part25, (0, 126));
                    controls.push(button.looks([0, 1, 0, 2, 3]).across().when(on));
                    let line = texts.get("GAME_PARTSSWITCH_NOEQUIP").to_owned();
                    art.push(write(title, line, Font::Small, WHITE, At::Left));
                    continue;
                }
                Some(i) => mine.get(i),
            };
            let Some(item) = item else {
                let left = Sprite(Sheet::Part27, [0, 118, 198, 53]);
                let right = Sprite(Sheet::Part26, [0, 203, 87, 53]);
                art.push(Art::Sprite(left, (298, 85 + down)));
                art.push(Art::Sprite(right, (496, 85 + down)));
                continue;
            };
            let slot = Slot {
                frame: Some(Sprite(Sheet::Frames, [104, 0, 36, 36])),
                ..shelf.slot(item, true)
            };
            controls.push(Control {
                id: ROW + n as u16,
                rect: place_of,
                kind: Kind::Slot(slot),
            });
            let line = crate::stock::name(item, tables, texts);
            let line = painter.small.shorten(&line, title[2]);
            art.push(write(title, line, Font::Small, WHITE, At::Left));
            let need = level(item, tables);
            let color = if need > shelf.wearer.level {
                RED
            } else {
                WHITE
            };
            let word = texts.get("GAME_ITEM_EQUIP_POSSIBLE_LV").to_owned();
            let at = [460, 113 + down, 144, 20];
            art.push(write(at, word, Font::Small, color, At::Left));
            let at = [556, 109 + down, 20, 20];
            art.push(write(at, need.to_string(), Font::Small, color, At::Left));
        }
        let worn: Vec<_> = PLACES.iter().filter_map(|p| bag.worn(*p)).collect();
        for (k, sum) in sums(&worn).into_iter().enumerate() {
            let (column, row) = match k {
                0..10 => (0, k),
                10..19 => (1, k - 10),
                _ => (2, k - 19),
            };
            let (x, y) = (289 + 108 * column, 310 + 10 * row as i32);
            let name = texts.get(&format!("GAME_DEMFORM_STATIC_{k}")).to_owned();
            let at = |x, w| [x, y - 4, w, 10];
            art.push(write(at(x - 4, 80), name, Font::Tiny, WHITE, At::Left));
            let sign = if sum > 0 { "+" } else { "" };
            // The original moves the left edge of the last column a little more with every row, which is a slip.
            let sum = format!("{sign}{sum}");
            art.push(write(at(x + 82, 25), sum, Font::Tiny, WHITE, At::Right));
        }
    }

    fn cost_limit(
        &self,
        (own, values, most): (&Own, &Values, [u32; 2]),
        art: &mut Vec<Art>,
        controls: &mut Vec<Control>,
        texts: &Texts,
        painter: &Painter,
    ) {
        let [put, needed] = self.ep.map(|n| n.max(0));
        let limit = own.cost_limit.unwrap_or(0);
        let full = needed == 0;
        let small = |[x, y, w, h]: [i32; 4], line: String, to| {
            // A number on the right stands in the middle of its height.
            let y = if matches!(to, At::Right) { y - 4 } else { y };
            text(painter, [x, y, w, h], Font::Small, line, WHITE, to)
        };
        let all = if full {
            "MAX".to_owned()
        } else {
            (put + needed).to_string()
        };
        art.extend([
            small([482, 143, 49, 14], put.to_string(), At::Right),
            small([551, 143, 49, 14], all, At::Right),
            small([592, 198, 21, 14], limit.to_string(), At::Middle),
            small(
                [441, 147, 14, 14],
                limit.div_ceil(81).to_string(),
                At::Middle,
            ),
            small([445, 66, 21, 14], own.points[3].to_string(), At::Right),
            small([525, 194, 21, 14], own.levels.level.to_string(), At::Right),
        ]);
        let sprite = |v, w| Sprite(Sheet::Part27, [0, v, w, 23]);
        if full {
            art.push(Art::Sprite(sprite(46, 256), (303, 111)));
            art.push(Art::Sprite(sprite(69, 44), (558, 111)));
        } else {
            let wide = (299.0 * put as f32 / (put + needed) as f32).round() as i32;
            art.push(Art::Stretch(sprite(0, 256), [303, 111, 303 + wide, 134]));
        }
        for (i, (first, second)) in totals(own, values, most).into_iter().enumerate() {
            let (x, y) = (165 * (i as i32 / 11), 222 + 17 * (i as i32 % 11));
            let name = texts.get(&format!("GAME_DEMCOST_PARAM_{i}")).to_owned();
            let mut write = |x0, w, line, to| {
                art.push(text(
                    painter,
                    [x0 + x, y, w, 12],
                    Font::Tiny,
                    line,
                    WHITE,
                    to,
                ));
            };
            write(286, 84, name, At::Left);
            if let Some(first) = first {
                write(393, 24, first.to_string(), At::Right);
            }
            write(423, 24, second.to_string(), At::Right);
        }
        let can = own.points[3] > 0 && !full && self.waits.is_none() && self.rests <= 0.0;
        let raise = Control::button(RAISE, [485, 59, 130, 33], Sheet::Part26, (0, 0));
        controls.push(raise.looks([0, 1, 0, 2, 3]).when(can));
    }
}

/// The values of the cost limit window, where there are two the lower or the plain one first (`0x6a3c00`).
fn totals(own: &Own, values: &Values, most: [u32; 2]) -> [(Option<i64>, i64); 21] {
    let kind = usize::from(values.attack).min(2);
    let fights = |i: usize| i64::from(values.fighting[i]);
    std::array::from_fn(|i| match i {
        0..3 => (None, own.most[i] as i64),
        3 | 4 => (None, i64::from(most[4 - i] / 10)),
        5..11 => {
            let (base, added) = (values.base[i - 5], values.added[i - 5]);
            (Some(base.into()), added.into())
        }
        11 => (Some(fights(1 + kind)), fights(4 + kind)),
        12 => (Some(fights(7)), fights(8)),
        13 | 14 => (None, fights(i)),
        15 => (Some(fights(9)), fights(10)),
        16 => (Some(fights(11)), fights(12)),
        // Avoiding, and the two speeds.
        _ => (None, fights(i - 2)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn parts_are_added_up() {
        let mut values = [0; 29];
        (values[12], values[1], values[8]) = (5, 2, 100);
        let one = Item {
            values,
            carry: [35, -20],
            ..Default::default()
        };
        let sums = sums(&[&one, &one]);
        assert_eq!((sums[0], sums[19], sums[27]), (10, 200, 4));
        assert_eq!((sums[16], sums[17]), (6, -4));
    }

    #[test]
    fn categories_go_round_and_have_parts() {
        assert_eq!((turn(0, true, 6), turn(5, false, 6)), (5, 0));
        assert_eq!(turn(0, true, 0), 0);
        let tables = Tables::open(Path::new("../../data")).unwrap();
        for (types, place) in &CATEGORIES {
            assert!(tables.items.values().any(|r| types.contains(&r.class)));
            assert_eq!(*types.start() < 0x7E, *place == 4);
        }
    }

    #[test]
    fn more_ep_only_once_at_a_time() {
        let mut ui = DemUi::default();
        let mut desktop = Desktop::default();
        let texts = Texts::open(Path::new("../../data")).unwrap();
        assert!(ui.raise(1, &mut desktop).is_none());
        ui.hear(&Dem::CostLimit([0, 1]), &mut desktop, &texts);
        assert!(ui.raise(1, &mut desktop).is_some() && ui.waits.is_some());
        let answer = |result| Dem::CostLimitIs {
            result,
            ep: [1, 2],
            cl: 9,
        };
        assert!(ui.hear(&answer(-2), &mut desktop, &texts).is_some());
        assert_eq!((ui.ep, ui.waits), ([0, 1], None));
        assert!(ui.hear(&answer(0), &mut desktop, &texts).is_none());
        assert_eq!((ui.ep, ui.rests), ([1, 2], 0.0));
        ui.raise(1, &mut desktop);
        ui.hear(&answer(0), &mut desktop, &texts);
        ui.hear(&answer(0), &mut desktop, &texts);
        assert_eq!(ui.rests, REST);
        assert_eq!(ui.close(&mut desktop).len(), 1);
        assert!(ui.close(&mut desktop).is_empty());
    }
}
