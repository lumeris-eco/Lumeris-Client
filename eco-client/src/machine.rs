//! What a DEM has more in its equipment window: how it looks as a machine, the parts of that, and who rides it.
//!
//! From eco.exe: the window `0x6bc820` and `0x6c0920`, the second figure `0x6c28e0`, the parts `0x8c72f0`, `0x6c1d80` and `0x6bf020`,
//! drawing `0x6bee40`.

use crate::actor::{Body, Loader};
use crate::bag::{Bag, PARTS};
use crate::doll::{CANVAS, LEAST, MOTIONS, SHOWN, View, ZOOM, aim, distance};
use crate::figure::{Canvas, Figure};
use crate::fitting::dress;
use crate::info::Texts;
use crate::look::Tables;
use crate::stock::{EQUIPMENT, SLOT, Shelf};
use crate::text::BROWN;
use crate::ui::{Art, Control, Desktop, Font, Kind, Painter, Sheet, Slot, Sprite, Window};
use crate::values::Wearer;
use eco_assets::map::Map;
use eco_protocol::item::{Carried, Item, WORN};
use eco_protocol::login::Character;
use eco_render::Renderer;

/// How much lower the second figure is than the first.
pub const LOWER: i32 = 255;
const RESET: u16 = 0x64;
const MOTION: u16 = 0x65;
const NEARER: u16 = 0x66;
const FARTHER: u16 = 0x67;
/// How much further to the right things are in the large window.
const RIGHT: i32 = 210;
const HALF: u32 = 0x80FF_FFFF;

/// Head, body, leg, back and arm, as places in the bag.
pub const PLACES: [u8; 5] = [PARTS + 6, PARTS + 11, PARTS + 12, PARTS + 13, PARTS + 14];
type Cells = [(i32, i32, i32); 6];
/// Where the parts are in the small window, and the outlines behind them: head, body, leg, back, right and left arm.
const CELLS: Cells = [
    (57, 347, 180),
    (57, 385, 144),
    (57, 423, 36),
    (57, 461, 0),
    (19, 385, 108),
    (95, 385, 72),
];

/// The same in the window of another player (`0x664ca0`).
pub const OTHERS: Cells = [
    (176, 27, 180),
    (176, 103, 144),
    (176, 141, 36),
    (176, 65, 0),
    (138, 65, 108),
    (214, 65, 72),
];

pub fn is_part(class: u8) -> bool {
    matches!(class, 0x76..=0x81)
}

/// One that is all parts at once.
pub fn is_set(class: u8) -> bool {
    matches!(class, 0x7A..=0x7D)
}

/// The server has parts in the places of clothes. Here they are apart from those, as in the original.
pub fn apart(news: &mut Carried, bag: &Bag, tables: &Tables) {
    let part = |kind: u32| tables.items.get(&kind).is_some_and(|r| is_part(r.class));
    let (place, kind) = match news {
        Carried::Add(item) => {
            let kind = item.kind;
            (&mut item.place, Some(kind))
        }
        Carried::Moved { item, place, .. } | Carried::PutOn { item, place, .. } => {
            (place, bag.get(*item).map(|i| i.kind))
        }
        _ => return,
    };
    if (WORN..PARTS).contains(place) && kind.is_some_and(part) {
        *place = place.saturating_add(PARTS);
    }
}

/// How a DEM looks as a person with what it wears, and as a machine with its parts, and the motions for that.
pub fn bodies(who: &Character, bag: &Bag, wearer: &Wearer, tables: &Tables) -> [(Body, u32); 2] {
    let of = |form: u8| {
        let worn = bag.items.iter().filter_map(|i| {
            let place = match form {
                0 => Some(i.place).filter(|p| (WORN..PARTS).contains(p)),
                _ => i.place.checked_sub(PARTS),
            };
            Some((place?, i.kind, i.look))
        });
        let mut worn: Vec<_> = worn.collect();
        // Every part for an arm is in both.
        let arm = worn.iter().find(|w| form == 1 && w.0 == 14);
        worn.extend(arm.map(|&(_, kind, look)| (15, kind, look)));
        let look = Character {
            form: form.into(),
            ..who.clone()
        };
        let (outfit, _) = dress(worn, &[], wearer, tables);
        let set = tables.set(&look, &outfit);
        (Body::Person(Box::new(look), outfit), set)
    };
    [of(0), of(1)]
}

pub struct Machine {
    pub figure: Figure,
    canvas: Canvas,
    motion: usize,
    /// As a person, and as a machine.
    pub bodies: [(Body, u32); 2],
}

impl Machine {
    pub fn new(bodies: [(Body, u32); 2]) -> Self {
        Self {
            figure: Figure::new(CANVAS, ZOOM),
            canvas: None,
            motion: 0,
            bodies,
        }
    }

    pub fn command(&mut self, control: u16) -> bool {
        match control {
            RESET => self.figure.view = View::new(ZOOM),
            MOTION => self.motion = (self.motion + 1) % MOTIONS.len(),
            NEARER | FARTHER => {}
            _ => return false,
        }
        true
    }

    pub fn update(
        &mut self,
        dt: f32,
        control: bool,
        map: &Map,
        desktop: &Desktop,
        (tables, loader): (&Tables, &mut Loader),
    ) {
        let held = match desktop.pressed() {
            Some((EQUIPMENT, NEARER)) => -1.0,
            Some((EQUIPMENT, FARTHER)) => 1.0,
            _ => 0.0,
        };
        let limits = (aim(false).1, LEAST, 0.5);
        let view = &mut self.figure.view;
        view.update(dt, held, desktop.cursor, control, limits);
        let (body, set) = self.bodies[1].clone();
        self.figure.actor.set = set;
        self.figure.actor.idle = Some(tables.act(set, MOTIONS[self.motion]));
        self.figure.update(dt, body, map, tables, loader);
    }

    pub fn draw(&mut self, renderer: &Renderer, painter: &mut Painter) {
        let ((height, pitch), distance) = (aim(false), distance(self.figure.view.zoom));
        self.figure.draw(
            (height, pitch, distance),
            &mut self.canvas,
            renderer,
            painter,
        );
    }

    /// Adds the second figure to the large window.
    pub fn prepare(&self, window: &mut Window, texts: &Texts) {
        let [left, top, right, bottom] = SHOWN;
        let place = [left, top + LOWER, right, bottom + LOWER];
        window.art.extend(self.figure.art(&self.canvas, place));
        window.art.extend(labels(texts));
        let wide = |id, x, y, w, h, v| {
            Control::button(id, [x, y + LOWER, w, h], Sheet::Wear, (0, v)).across()
        };
        let arrow =
            |id, x, u| Control::button(id, [x, 245 + LOWER, 21, 22], Sheet::Part06, (u, 51));
        window.controls.extend([
            wide(RESET, 16, 254, 56, 16, 131),
            wide(MOTION, 12, 230, 64, 18, 183),
            arrow(NEARER, 157, 186),
            arrow(FARTHER, 185, 144),
        ]);
    }
}

pub fn labels(texts: &Texts) -> [Art; 2] {
    [(0, 27), (1, 327)].map(|(form, y)| {
        let text = texts.get(&format!("GAME_EQUIP_FORM_{form}")).to_owned();
        Art::Text(Font::Usual, (7, y), text, BROWN, false)
    })
}

/// The part that shows in each of the cells, and whether it is only a copy there.
fn shown(bag: &Bag, class: impl Fn(&Item) -> u8) -> [Option<(&Item, bool)>; 6] {
    let mut cells = [0, 1, 2, 3, 4, 4].map(|n| bag.worn(PLACES[n]).map(|i| (i, false)));
    if let Some((arm, copy)) = &mut cells[5] {
        *copy = true;
        if is_set(class(arm)) {
            let copy = Some((*arm, true));
            cells[..4].fill(copy);
        }
    }
    cells
}

/// Adds the cells with the parts that are in this bag, so far to the right.
pub fn parts(window: &mut Window, bag: &Bag, places: Cells, right: i32, shelf: &mut Shelf) {
    let (tables, texts) = (shelf.tables, shelf.texts);
    let class = |item: &Item| tables.items.get(&item.kind).map_or(0, |r| r.class);
    let cells = shown(bag, class).into_iter().zip(places).enumerate();
    for (n, (part, (x, y, u))) in cells {
        let mut slot = match part {
            Some((item, _)) => shelf.slot(item, false),
            None => Slot {
                tip: texts.get(&format!("GAME_DEMEQUIP_PLACE_{n}")).to_owned(),
                ..Default::default()
            },
        };
        if let (Some((_, true)), Some(picture)) = (part, &mut slot.picture) {
            picture.2 = HALF;
        }
        slot.frame = Some(Sprite(Sheet::Part25, [u, 162, 36, 36]));
        window.controls.push(Control {
            id: SLOT + u16::from(PARTS) + n as u16,
            rect: [x + right, y, x + right + 36, y + 36],
            kind: Kind::Slot(slot),
        });
    }
}

/// Adds the parts to the equipment window. `riders`: which of the three places for them are taken.
pub fn fill(window: &mut Window, large: bool, riders: [bool; 3], shelf: &mut Shelf) {
    let texts = shelf.texts;
    let right = if large { RIGHT } else { 0 };
    parts(window, shelf.bag, CELLS, right, shelf);
    for (n, taken) in riders.into_iter().enumerate() {
        let (x, y) = (99 + right, 443 + 18 * n as i32);
        let from = [96 + 34 * n as i32, if taken { 88 } else { 103 }, 34, 15];
        let mark = Sprite(Sheet::Part27, from);
        window.art.push(Art::Sprite(mark, (x, y)));
        window.controls.push(Control {
            id: 0,
            rect: [x, y, x + 34, y + 15],
            kind: Kind::Tip(texts.get(&format!("GAME_DEMEQUIP_RIDE_{n}")).to_owned()),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn item(id: u32, kind: u32, place: u8) -> Item {
        Item {
            id,
            kind,
            place,
            ..Default::default()
        }
    }

    #[test]
    fn parts_are_apart_from_clothes() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let mut bag = Bag::default();
        let hear = |mut news: Carried, bag: &mut Bag| {
            apart(&mut news, bag, &tables);
            bag.hear(news);
        };
        hear(Carried::Add(Box::new(item(1, 50_000_000, 11))), &mut bag);
        hear(Carried::Add(Box::new(item(2, 81_001_800, 2))), &mut bag);
        let on = Carried::PutOn {
            item: 2,
            place: 11,
            result: 0,
            range: 1,
        };
        hear(on, &mut bag);
        assert_eq!(bag.worn(11).map(|i| i.id), Some(1));
        assert_eq!(bag.worn(PLACES[1]).map(|i| i.id), Some(2));
        let off = Carried::Moved {
            item: 2,
            result: 0,
            place: 2,
        };
        hear(off, &mut bag);
        assert_eq!(bag.get(2).map(|i| i.place), Some(2));
    }

    #[test]
    fn a_machine_shows_its_parts() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let who = Character {
            race: 3,
            ..Default::default()
        };
        let wearer = Wearer {
            race: 3,
            level: 60,
            ..Default::default()
        };
        let mut bag = Bag::default();
        bag.items.push(item(1, 81_001_800, PLACES[0]));
        bag.items.push(item(2, 81_500_600, PLACES[4]));
        let [person, machine] = bodies(&who, &bag, &wearer, &tables);
        let pictures = |(body, _): &(Body, u32)| match body {
            Body::Person(_, outfit) => [0, 8, 9].map(|i| outfit.pictures[i]),
            _ => panic!("not a person"),
        };
        assert_eq!(pictures(&person), [0; 3]);
        let [head, right, left] = pictures(&machine);
        assert!(head == 81_001_800 && right != 0 && right == left);
    }

    #[test]
    fn arms_and_sets_are_shown_more_than_once() {
        let mut bag = Bag::default();
        bag.items.push(item(1, 0, PLACES[0]));
        bag.items.push(item(2, 0, PLACES[4]));
        let ids = |class: u8| {
            let cells = shown(&bag, |_| class);
            cells.map(|c| c.map(|(i, copy)| (i.id, copy)))
        };
        let (arm, copy) = (Some((2, false)), Some((2, true)));
        assert_eq!(ids(0x76), [Some((1, false)), None, None, None, arm, copy]);
        assert_eq!(ids(0x7A), [copy, copy, copy, copy, arm, copy]);
    }
}
