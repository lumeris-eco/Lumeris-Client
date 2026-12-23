//! The partner beside the item information.
//!
//! From eco.exe: `0x74ad90`, the camera `0x742000`, its buttons `0x745170`.

use crate::actor::{Body, Loader};
use crate::figure::{Canvas, Figure};
use crate::item_info::{INFO, WIDTH};
use crate::item_more::other;
use crate::look::Tables;
use crate::ui::{Art, CLOSE, Control, Desktop, Painter, Sheet, Window};
use eco_assets::map::Map;
use eco_protocol::item::Item;
use eco_render::Renderer;

const TOGGLE: u16 = 0x70;
const RESET: u16 = 0x71;
const NEARER: u16 = 0x72;
const FARTHER: u16 = 0x73;
/// Left, right, up and down.
const MOVE: u16 = 0x74;

const MORE: i32 = 280;
/// The figure at the largest size of the window, of which the middle is shown.
const CANVAS: (i32, i32) = (260, 362);
const ZOOM: f32 = 0.4;

/// Look and size of a partner.
type Partner = (u32, f32);

#[derive(Default)]
pub struct Side {
    pub closed: bool,
    figure: Option<Figure>,
    canvas: Canvas,
}

/// The partner in an item, or the one that it is made to look like.
fn partner(item: &Item, tables: &Tables) -> Option<Partner> {
    let row = tables.items.get(&item.kind)?;
    let look = other(item, row.class, tables).unwrap_or(row);
    let info = tables.pets.partner(look.pet);
    let robot = || tables.pets.pet(look.pet).filter(|_| row.class == 0x57);
    let info = info.or_else(robot)?;
    matches!(row.class, 0x55 | 0x57 | 0x58).then_some((info.pict, info.scale.unwrap_or(1.0)))
}

impl Side {
    pub fn command(&mut self, control: u16) {
        match control {
            TOGGLE => self.closed = !self.closed,
            RESET => self.figure = None,
            _ => {}
        }
    }

    pub fn figure(&mut self) -> Option<&mut Figure> {
        self.figure.as_mut()
    }

    pub fn over(&self, desktop: &mut Desktop) -> bool {
        let beside = desktop.under().is_some_and(|(id, _)| id == INFO);
        let left = desktop.window(INFO).map_or(0, |w| w.at.0);
        beside && self.figure.is_some() && desktop.cursor.0 >= left + WIDTH
    }

    pub fn update(
        &mut self,
        dt: f32,
        item: Option<&Item>,
        control: bool,
        map: &Map,
        desktop: &mut Desktop,
        (tables, loader): (&Tables, &mut Loader),
    ) {
        let item = item.filter(|_| desktop.window(INFO).is_some() && !self.closed);
        let Some((look, size)) = item.and_then(|i| partner(i, tables)) else {
            self.figure = None;
            return;
        };
        let figure = self.figure.get_or_insert_with(|| Figure::new(CANVAS, ZOOM));
        let held = desktop.pressed().filter(|c| c.0 == INFO);
        let held = held.and_then(|c| c.1.checked_sub(NEARER));
        figure.steer(dt, held, desktop.cursor, control, (0.0, 0.0, 0.2));
        figure.actor.scale = size;
        figure.actor.set = tables.follower_set(false, look, 0);
        figure.update(dt, Body::Creature(look), map, tables, loader);
    }

    pub fn draw(&mut self, renderer: &Renderer, painter: &mut Painter) {
        if let Some(figure) = &mut self.figure {
            let camera = (120.0, 0.0, 300.0 + 1200.0 * figure.view.zoom);
            figure.draw(camera, &mut self.canvas, renderer, painter);
        }
    }

    /// Makes the window as wide as it has to be.
    pub fn prepare(
        &self,
        item: &Item,
        tables: &Tables,
        window: &mut Window,
        controls: &mut Vec<Control>,
    ) {
        let there = partner(item, tables).is_some();
        let open = there && !self.closed;
        let wide = if open { WIDTH + MORE } else { WIDTH };
        window.limits = Some([wide, wide, 248, 402]);
        window.size.0 = wide;
        if there {
            let u = if open { 128 } else { 160 };
            let toggle = Control::button(TOGGLE, [274, 49, 16, 15], Sheet::Buttons, (u, 240));
            controls.push(toggle.looks([0, 0, 1, 1, 0]).across());
        }
        if !open {
            return;
        }
        for close in controls.iter_mut().filter(|c| c.id == CLOSE) {
            close.rect = [wide - 28, -13, wide - 4, 11];
        }
        let h = window.size.1;
        let art: Option<Art> = self
            .figure
            .as_ref()
            .and_then(|f| f.art(&self.canvas, [305, 25, 565, h - 15]));
        window.art.extend(art);
        let arrows = [(510, 120, 42), (536, 120, 63), (523, 144, 0), (523, 96, 21)];
        for (id, (x, up, u)) in (MOVE..).zip(arrows) {
            let at = [x, h - up, 21, 22];
            controls.push(Control::button(id, at, Sheet::Places, (u, 212)));
        }
        for (id, x, u) in [(NEARER, 510, 186), (FARTHER, 536, 144)] {
            let at = [x, h - 66, 21, 22];
            controls.push(Control::button(id, at, Sheet::Part06, (u, 51)));
        }
        let reset = Control::button(RESET, [506, h - 38, 56, 16], Sheet::Wear, (0, 131));
        controls.push(reset.across());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stock::as_new;
    use std::path::Path;

    #[test]
    fn a_partner_is_shown() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        // Bawoo Bawoo, and the same with the look of Cocoa.
        let mut item = as_new(10_006_650, &tables);
        assert_eq!(partner(&item, &tables), Some((10_120_100, 1.0)));
        item.look = 10_006_651;
        assert_eq!(partner(&item, &tables), Some((10_610_000, 1.0)));
        // One of the robots, but no animal of the old kind.
        let robot = partner(&as_new(10_018_750, &tables), &tables);
        assert_eq!(robot, Some((10_840_000, 1.0)));
        assert_eq!(partner(&as_new(10_017_920, &tables), &tables), None);
        // Nothing beside a potion.
        assert_eq!(partner(&as_new(10_000_102, &tables), &tables), None);
    }
}
