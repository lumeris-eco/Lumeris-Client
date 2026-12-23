//! The window that shows how something from a shop would look.
//!
//! From eco.exe: the window `0x8095b0` and `0x808240`, trying on `0x8cd510`, places by type `0x8cc0c0`, kinds of weapons `0x8ca220`, who
//! has a button for it `0x7d1da0` and `0x746d90`.
//!
//! Faces and hair have their own windows, see [`crate::tryon`].

use crate::actor::{Body, Loader};
use crate::bag::{Bag, PARTS};
use crate::doll::{LEAST, MOTIONS, ZOOM, distance};
use crate::figure::{Canvas, Figure};
use crate::item_info::INFO;
use crate::look::{self, COLOR, Tables};
use crate::stock::{Shelf, wearable};
use crate::tryon::SWITCHER;
use crate::ui::{Art, CLOSE, Control, Desktop, OK, Painter, Sheet, Window};
use crate::values::Wearer;
use eco_assets::map::Map;
use eco_protocol::item::WORN;
use eco_protocol::login::Character;
use eco_protocol::map::Outfit;
use eco_render::Renderer;

pub const WINDOW: u16 = 0xDAC;
const RESET: u16 = 0xDAF;
const MOTION: u16 = 0xDB0;
const NEARER: u16 = 0xDB1;
const FARTHER: u16 = 0xDB2;

const SIZE: (i32, i32) = (219, 410);
const SHOWN: [i32; 4] = [0, 16, 219, 410];
const HEIGHT: f32 = 112.0;
const PITCH: f32 = 0.1745;
const FURNITURE: u8 = 0x14;

/// Whether something has a button for this window, and then whether it is the one with furniture on it.
pub fn button(row: &look::Item, wearer: &Wearer) -> Option<bool> {
    if wearable(row.class) && !matches!(row.class, 0x41 | 0x42 | 0x54..=0x58) {
        return wearer.can_wear(row).then_some(false);
    }
    (row.class == FURNITURE || row.column(COLOR) > 0).then_some(true)
}

/// The same in a shop, which also lets faces be tried.
pub fn button_in_shop(row: &look::Item, wearer: &Wearer) -> Option<bool> {
    button(row, wearer).or((row.class == SWITCHER).then_some(true))
}

/// The same in other places, which also let hair be tried.
pub fn button_with_hair(item: u32, row: &look::Item, shelf: &Shelf) -> Option<bool> {
    let mut hair = shelf.texts.hair_of(item, shelf.wearer.gender);
    let button = || button(row, &shelf.wearer);
    hair.next().map_or_else(button, |_| Some(true))
}

#[derive(Default)]
pub struct Fitting {
    figure: Option<Figure>,
    canvas: Canvas,
    /// What is tried on and what it looks like, the last one at the end.
    goods: Vec<(u32, u32)>,
    motion: usize,
    /// The window with the button.
    from: u16,
}

/// The place that an item goes to, and those that it empties. `worn`: types of what is worn.
fn places(class: u8, two_handed: bool, worn: &[u8]) -> (&'static [u8], Vec<u8>) {
    let on = |any: &[u8]| any.iter().any(|c| worn.contains(c));
    let (own, also): (&[u8], &[u8]) = match class {
        0x36 => (&[6], &[7]),
        0x37 => (&[7], &[6]),
        0x38 => (&[8], &[9]),
        0x39 | 0x51 => (&[10], &[]),
        0x3A | 0x40 | 0x6B => (&[15], &[]),
        0x3B | 0x3E | 0x7F => (&[11], &[]),
        0x3C if on(&[0x4D]) => (&[12], &[16]),
        0x3C | 0x80 => (&[12], &[]),
        0x3D | 0x53 | 0x81 => (&[13], &[]),
        0x3F => (&[16], &[]),
        0x41 if !on(&[0x66]) => (&[14], &[]),
        0x42 if !on(&[0x67, 0x68, 0x69]) => (&[15], &[]),
        0x43 => (&[17], &[]),
        0x44 if on(&[0x46, 0x47, 0x4D]) => (&[11], &[12, 16]),
        0x44 | 0x4B => (&[11], &[12]),
        0x45 if on(&[0x46, 0x47, 0x4D]) => (&[12], &[16]),
        0x45 => (&[12], &[]),
        0x46 if on(&[0x44, 0x45, 0x70]) => (&[16], &[12]),
        0x46 => (&[16], &[]),
        0x47 => (&[16], &[12]),
        0x48 => (&[6], &[7, 8, 9]),
        0x49 => (&[7], &[]),
        0x4A => (&[9], &[]),
        0x4C => (&[11], &[12, 16, 17]),
        0x4D if on(&[0x4B]) => (&[16], &[]),
        0x4D => (&[16], &[12]),
        0x4E => (&[11], &[8, 9, 12, 16, 17]),
        0x4F => (&[11], &[6, 7, 8, 9, 12, 16, 17]),
        0x50 => (&[11], &[6, 7, 8, 9, 10, 12, 13, 14, 15, 16, 17, 18, 19]),
        0x52 => (&[19], &[]),
        0x54..=0x58 => (&[18], &[]),
        0x66 => (&[15], &[14]),
        0x67..=0x69 => (&[14], &[15]),
        0x70 if on(&[0x3F, 0x46]) => (&[14], &[11, 12, 15, 18]),
        0x70 => (&[14], &[11, 12, 15, 16, 18]),
        0x74 | 0x75 => (&[14], &[12, 15, 16]),
        0x76..=0x79 => (&[14, 15], &[]),
        0x7A..=0x7D => (&[6, 11, 12, 13, 14, 15], &[]),
        0x7E => (&[6], &[]),
        0x5D..=0x73 | 0x82 if two_handed => (&[14], &[15]),
        0x5D..=0x73 | 0x82 => (&[14], &[]),
        _ => (&[], &[]),
    };
    (own, also.to_vec())
}

/// The number that the server gives to a kind of weapon.
fn weapon(class: u8) -> u32 {
    let n = u32::from(class);
    match class {
        0x5D..=0x6C => n - 0x5C,
        0x6D..=0x70 => n - 0x6D + 0x13,
        0x71 => 0x11,
        0x72 => 0x12,
        0x73 => 0x17,
        0x74 => 0x21,
        0x75 => 0x22,
        0x76..=0x7D => n - 0x76 + 0x18,
        0x82 => 0x20,
        _ => 0,
    }
}

/// How somebody who wears `worn` (place, item and what it looks like) looks with the goods.
pub fn dress(
    mut worn: Vec<(u8, u32, u32)>,
    goods: &[(u32, u32)],
    wearer: &Wearer,
    tables: &Tables,
) -> (Outfit, Option<u8>) {
    let looks = |&(_, item, look): &(u8, u32, u32)| if look != 0 { look } else { item };
    let class = |item: u32| tables.items.get(&item).map_or(0, |r| r.class);
    // Everything stands in all places that it fills.
    let fills = |item: &(u8, u32, u32), types: &[u8]| {
        let row = tables.items.get(&item.1);
        let (own, mut also) = row.map_or((&[][..], Vec::new()), |r| {
            places(r.class, r.two_handed, types)
        });
        also.extend(own);
        also.push(item.0);
        also
    };
    let mut color = None;
    for &(goods, look) in goods {
        let Some(row) = tables.items.get(&goods) else {
            continue;
        };
        let types: Vec<u8> = worn.iter().map(|w| class(looks(w))).collect();
        let (own, also) = places(row.class, row.two_handed, &types);
        let taken = |p: &u8| own.contains(p) || also.contains(p);
        worn.retain(|w| !fills(w, &types).iter().any(taken));
        worn.extend(own.iter().map(|place| (*place, goods, look)));
        if let color_of @ 1.. = row.column(COLOR) {
            color = Some(color_of as u8);
        }
    }
    let fits = |item: u32| {
        let row = tables.items.get(&item);
        row.is_some_and(|r| wearer.can_wear(r))
    };
    worn.retain(|w| fits(w.1));
    let mut outfit = Outfit {
        pictures: vec![0; 14],
        hands: [vec![0; 3], vec![0; 3]],
        ..Default::default()
    };
    for item in &worn {
        let place = usize::from(item.0.saturating_sub(6));
        if let Some((picture, row)) = outfit
            .pictures
            .get_mut(place)
            .zip(tables.items.get(&looks(item)))
        {
            *picture = row.pict;
        }
        // The left hand is the first, and its motions are the same in both forms (`0x8cd510`).
        if let Some(row) = tables.items.get(&looks(item)) {
            let ([normal, other], kind) = (row.sets, weapon(row.class));
            match item.0 {
                14 => outfit.hands[1] = vec![normal, other, kind],
                15 => outfit.hands[0] = vec![normal, normal, kind],
                _ => {}
            }
        }
    }
    (outfit, color)
}

impl Fitting {
    /// Shows something in the window, given with what it looks like.
    pub fn try_on(
        &mut self,
        item: (u32, u32),
        (from, at): (u16, (i32, i32)),
        desktop: &mut Desktop,
    ) {
        if let Some(window) = desktop.take(WINDOW) {
            desktop.open(window);
        } else {
            *self = Self {
                figure: Some(Figure::new((SIZE.0, SIZE.1 - SHOWN[1]), ZOOM)),
                canvas: self.canvas.take(),
                ..Default::default()
            };
            let (w, h) = desktop.size;
            desktop.open(Window {
                id: WINDOW,
                at: (at.0.min(w - SIZE.0).max(0), at.1.min(h - SIZE.1).max(0)),
                size: SIZE,
                ..Default::default()
            });
        }
        self.from = from;
        if self.goods.last() != Some(&item) {
            self.goods.push(item);
        }
    }

    pub fn close(&mut self, desktop: &mut Desktop) {
        desktop.close(WINDOW);
        self.figure = None;
    }

    pub fn command(&mut self, control: u16, desktop: &mut Desktop, tables: &Tables) {
        match control {
            CLOSE | OK => self.close(desktop),
            // Furniture goes on showing (`0x808830`).
            RESET => {
                let last = self.goods.pop();
                let shown = last.filter(|g| tables.more.furniture.contains_key(&g.0));
                (self.goods, self.motion) = (shown.into_iter().collect(), 0);
            }
            MOTION => self.motion = (self.motion + 1) % MOTIONS.len(),
            _ => {}
        }
    }

    pub fn figure(&mut self) -> Option<&mut Figure> {
        self.figure.as_mut()
    }

    /// Whether the mouse is over the figure.
    pub fn over(&self, desktop: &mut Desktop) -> bool {
        let under = desktop.under();
        self.figure.is_some()
            && under.is_some_and(|(id, control)| id == WINDOW && control.is_none())
    }

    pub fn update(
        &mut self,
        dt: f32,
        control: bool,
        (look, bag, wearer): (&Character, &Bag, &Wearer),
        map: &Map,
        desktop: &mut Desktop,
        (tables, loader): (&Tables, &mut Loader),
    ) {
        // It goes with the shop.
        if self.from != INFO && desktop.window(self.from).is_none() {
            self.close(desktop);
        }
        if desktop.window(WINDOW).is_none() {
            self.figure = None;
        }
        let Some(figure) = &mut self.figure else {
            return;
        };
        let held = match desktop.pressed() {
            Some((WINDOW, NEARER)) => -1.0,
            Some((WINDOW, FARTHER)) => 1.0,
            _ => 0.0,
        };
        let limits = (PITCH, LEAST, 0.5);
        figure
            .view
            .update(dt, held, desktop.cursor, control, limits);
        let thing = self
            .goods
            .last()
            .and_then(|g| tables.more.furniture.get(&g.0));
        if let Some(thing) = thing {
            figure.actor.idle = Some(look::motion(thing.motion));
            figure.update(dt, Body::Creature(thing.pict), map, tables, loader);
            // The one before shows until this one is loaded.
            if !figure.actor.waiting() {
                figure.actor.scale = thing.scale;
            }
            return;
        }
        let worn = bag
            .items
            .iter()
            .filter(|i| (WORN..PARTS).contains(&i.place));
        let worn = worn.map(|i| (i.place, i.kind, i.look)).collect();
        let (outfit, color) = dress(worn, &self.goods, wearer, tables);
        let mut look = look.clone();
        look.hair_color = color.map_or(look.hair_color, Into::into);
        figure.actor.set = tables.set(&look, &outfit);
        figure.actor.idle = Some(tables.act(figure.actor.set, MOTIONS[self.motion]));
        let body = Body::Person(Box::new(look), outfit);
        figure.update(dt, body, map, tables, loader);
        if !figure.actor.waiting() {
            figure.actor.scale = 1.0;
        }
    }

    pub fn draw(&mut self, renderer: &Renderer, painter: &mut Painter) {
        if let Some(figure) = &mut self.figure {
            let camera = (HEIGHT, PITCH, distance(figure.view.zoom));
            figure.draw(camera, &mut self.canvas, renderer, painter);
        }
    }

    pub fn prepare(&self, desktop: &mut Desktop) {
        let (Some(figure), Some(window)) = (&self.figure, desktop.window(WINDOW)) else {
            return;
        };
        window.art = figure.art(&self.canvas, SHOWN).into_iter().collect();
        window.art.push(Art::Fill([1, 374, 218, 375], 0xFF2F_1E18));
        let wide = |id, at, v| Control::button(id, at, Sheet::Wear, (0, v)).across();
        let arrow = |id, x, u| Control::button(id, [x, 350, 21, 22], Sheet::Part06, (u, 51));
        window.refill(vec![
            Control::button(CLOSE, [150, 384, 56, 16], Sheet::Buttons, (56, 0)),
            wide(RESET, [16, 384, 56, 16], 131),
            wide(MOTION, [12, 350, 64, 18], 183),
            arrow(NEARER, 157, 186),
            arrow(FARTHER, 185, 144),
        ]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn furniture_has_a_model() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        // The memory bookshelf.
        let thing = &tables.more.furniture[&31_000_000];
        assert!(tables.creature(thing.pict).is_some() && thing.scale > 0.0 && thing.motion == 111);
        let row = &tables.items[&31_000_000];
        assert_eq!(button(row, &Wearer::default()), Some(true));
    }

    #[test]
    fn furniture_shows_after_a_reset() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let mut desktop = Desktop::default();
        desktop.resize((1024, 768));
        let mut fitting = Fitting::default();
        let shelf = (31_000_000, 0);
        for (last, left) in [(shelf, vec![shelf]), ((1, 0), vec![])] {
            fitting.try_on(last, (INFO, (0, 0)), &mut desktop);
            fitting.command(RESET, &mut desktop, &tables);
            assert_eq!(fitting.goods, left);
        }
    }

    #[test]
    fn what_can_be_looked_at() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let strong = Wearer {
            level: 200,
            base: [999; 6],
            ..Default::default()
        };
        let child = Wearer::default();
        let of = |class: u8, able: bool| {
            let who = if able { &strong } else { &child };
            let right = |r: &look::Item| !wearable(class) || who.can_wear(r) == able;
            let mut items = tables.items.values();
            let found = items.find(|r| r.class == class && r.column(COLOR) == 0 && right(r));
            button(found.unwrap(), who)
        };
        // Clothes and weapons if they can be worn, furniture always, arrows, pets and potions never.
        assert_eq!([0x3B, 0x5E].map(|c| of(c, true)), [Some(false); 2]);
        assert_eq!((of(0x3B, false), of(0x14, false)), (None, Some(true)));
        assert_eq!([0x41, 0x54, 1].map(|c| of(c, true)), [None; 3]);
        let mut items = tables.items.values();
        let dye = items.find(|i| i.column(COLOR) != 0).unwrap();
        assert_eq!(button(dye, &child), Some(true));
    }

    #[test]
    fn the_whole_figure_shows() {
        let height = SHOWN[3] - SHOWN[1];
        let figure = Figure::new((SIZE.0, height), ZOOM);
        let view = figure.camera((HEIGHT, PITCH, distance(ZOOM)));
        let up = |y| view.project_point3(glam::Vec3::new(0.0, y, 0.0)).y;
        // This much of the canvas is in the window.
        let shown = height as f32 / 512.0;
        assert!(up(HEIGHT).abs() < 0.001);
        assert!(up(0.0) > -shown && up(170.0) < shown);
    }

    #[test]
    fn goods_take_the_place_of_what_is_worn() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let wearer = Wearer {
            level: 200,
            base: [999; 6],
            ..Default::default()
        };
        let find = |class: u8, two: bool| {
            let fits = |r: &look::Item| r.class == class && r.two_handed == two && r.pict > 0;
            let all = tables.items.iter();
            let all = all.filter(|(_, r)| fits(r) && wearer.can_wear(r));
            *all.map(|(id, _)| id).min().unwrap()
        };
        let picture = |item: u32| tables.items[&item].pict;
        let (upper, lower, shield) = (find(0x3B, false), find(0x3C, false), find(0x40, false));
        let worn = vec![(11, upper, 0), (12, lower, 0), (15, shield, 0)];
        let look = |goods: &[u32]| {
            let goods: Vec<_> = goods.iter().map(|g| (*g, 0)).collect();
            dress(worn.clone(), &goods, &wearer, &tables).0
        };

        let now = look(&[]);
        assert_eq!(
            [5, 6, 9].map(|i| now.pictures[i]),
            [upper, lower, shield].map(picture)
        );
        // A dress is for both, and a weapon for two hands leaves none for the shield.
        let (gown, bow) = (find(0x4B, false), find(0x66, false));
        let new = look(&[gown, bow]);
        assert_eq!((new.pictures[5], new.pictures[6]), (picture(gown), 0));
        assert_eq!((new.pictures[9], new.pictures[8]), (picture(bow), 0));
        assert_eq!(new.hands[0][2], 10);
        // Of two weapons the right one counts, as the second.
        let (left, sword) = (find(0x6B, false), find(0x5E, false));
        let both = dress(vec![(14, sword, 0), (15, left, 0)], &[], &wearer, &tables).0;
        assert_eq!(look::weapon_kind(&both), 2);
        // Trousers take a dress off, but do not bring the old coat back.
        let new = look(&[gown, lower]);
        assert_eq!((new.pictures[5], new.pictures[6]), (0, picture(lower)));
        // Something made to look like another is shown as that one.
        let new = dress(worn.clone(), &[(gown, upper)], &wearer, &tables).0;
        assert_eq!((new.pictures[5], new.pictures[6]), (picture(upper), 0));
        // Nothing for who may not wear it.
        let child = Wearer::default();
        let nobody = dress(worn.clone(), &[(bow, 0)], &child, &tables).0;
        assert_eq!(nobody.pictures[9], 0);
    }
}
