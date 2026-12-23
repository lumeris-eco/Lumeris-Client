//! The figure of the monster in the note, and its camera.
//!
//! From eco.exe: who it is `0x79cc80`, the camera `0x795450` and `0x799dc0`, black ones `0x938230`.

use crate::actor::{Actor, Body, Kind, Loader};
use crate::doll::View;
use crate::figure::{Canvas, Figure};
use crate::look::{Monster, Tables};
use crate::ui::{Art, Control, Painter, Sheet};
use eco_assets::map::Map;
use eco_render::Renderer;

const PLACE: [i32; 4] = [236, 87, 708, 400];
const ZOOM: f32 = 0.4;
const HEIGHT: f32 = 120.0;
/// Left, right, up, down, nearer and farther, and back to where it began.
const STEER: u16 = 0x2858;
pub const RESET: u16 = 0x285E;
/// The same for [`Figure::steer`].
const WAYS: [u16; 6] = [2, 3, 4, 5, 0, 1];

#[derive(Default)]
pub struct Sight {
    figure: Option<Figure>,
    canvas: Canvas,
}

impl Sight {
    /// Another monster: its motion starts, and the camera is where it began.
    pub fn renew(&mut self) {
        if let Some(figure) = &mut self.figure {
            figure.actor = Actor::new(Kind::Player);
        }
        self.reset();
    }

    pub fn reset(&mut self) {
        if let Some(figure) = &mut self.figure {
            figure.view = View::new(ZOOM);
        }
    }

    pub fn figure(&mut self) -> Option<&mut Figure> {
        self.figure.as_mut()
    }

    pub fn holds((x, y): (i32, i32)) -> bool {
        crate::ui::inside(PLACE, (x, y))
    }

    /// `own`: how the player looks, for the monster that copies that. `held`: a button of the window that is down.
    pub fn update(
        &mut self,
        dt: f32,
        (monster, own, known): (&Monster, Option<Body>, bool),
        (held, cursor, control): (Option<u16>, (i32, i32), bool),
        map: &Map,
        (tables, loader): (&Tables, &mut Loader),
    ) {
        let [left, top, right, bottom] = PLACE;
        let figure = self.figure.get_or_insert_with(|| {
            let mut figure = Figure::new((right - left, bottom - top), ZOOM);
            figure.ground = 0xFFFF_FFFF;
            figure
        });
        if figure.actor.black == known {
            figure.actor = Actor::new(Kind::Player);
            figure.actor.black = !known;
        }
        let held = held.and_then(|id| WAYS.get(usize::from(id.checked_sub(STEER)?)));
        figure.steer(dt, held.copied(), cursor, control, (0.0, 0.0, 0.2));
        let body = match own {
            Some(own) => {
                if let Body::Person(look, outfit) = &own {
                    figure.actor.set = tables.set(look, outfit);
                }
                own
            }
            None => {
                (figure.actor.set, figure.actor.scale) = (monster.set, monster.scale);
                Body::Creature(monster.pict)
            }
        };
        figure.update(dt, body, map, tables, loader);
    }

    pub fn draw(&mut self, renderer: &Renderer, painter: &mut Painter) {
        if let Some(figure) = &mut self.figure {
            let camera = (HEIGHT, 0.0, 300.0 + 1200.0 * figure.view.zoom);
            figure.draw(camera, &mut self.canvas, renderer, painter);
        }
    }

    pub fn art(&self) -> Option<Art> {
        self.figure.as_ref()?.art(&self.canvas, PLACE)
    }

    /// One that is not known yet is not looked at from anywhere else, and material does not move.
    pub fn controls(known: bool, material: bool) -> impl Iterator<Item = Control> {
        let steer = [
            (654, 296, Sheet::Places, (42, 212)),
            (680, 296, Sheet::Places, (63, 212)),
            (667, 272, Sheet::Places, (0, 212)),
            (667, 320, Sheet::Places, (21, 212)),
            (654, 350, Sheet::Part06, (186, 51)),
            (680, 350, Sheet::Part06, (144, 51)),
        ];
        let steer = (STEER..).zip(steer).map(|(id, (x, y, sheet, from))| {
            let button = Control::button(id, [x, y, 21, 22], sheet, from);
            match sheet {
                Sheet::Places => button.looks([0, 1, 40, 41, 0]),
                _ => button,
            }
        });
        let reset = Control::button(RESET, [650, 378, 56, 16], Sheet::Wear, (0, 131)).across();
        let first = if material { 4 } else { 0 };
        let all = steer.skip(first).chain([reset]);
        all.filter(move |_| known)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::Loaded;
    use crate::character::Wardrobe;
    use crate::scenery::Land;
    use std::path::Path;

    #[test]
    fn what_is_not_known_is_black() {
        let data = Path::new("../../data");
        let map = Land::load(data, 30_203_000).unwrap().map;
        let mut wardrobe = Wardrobe::open(data).unwrap();
        let renderer = crate::viewer::tests::renderer(&mut wardrobe);
        let tables = &wardrobe.tables;
        let (mut loader, mut sight) = (Loader::start(data.into()), Sight::default());
        let monster = &tables.monsters[&10_000_000];
        for known in [false, true] {
            let go = |sight: &mut Sight, loader: &mut Loader| {
                let who = (monster, None, known);
                let hands = (Some(STEER + 1), (0, 0), false);
                sight.update(0.1, who, hands, &map, (tables, loader));
            };
            go(&mut sight, &mut loader);
            let Loaded::Figure(ticket, figure) = loader.loaded.recv().unwrap() else {
                panic!("figure");
            };
            let actor = &mut sight.figure().unwrap().actor;
            assert_eq!(actor.black, !known);
            assert!(actor.arrive(ticket, figure, &renderer).is_none());
            go(&mut sight, &mut loader);
            let figure = sight.figure().unwrap();
            let picture = crate::viewer::tests::picture(&renderer);
            let (all, _) = figure
                .actor
                .place(&renderer, glam::Vec3::ZERO, glam::Quat::IDENTITY)
                .unwrap();
            let view = figure.camera((HEIGHT, 0.0, 780.0));
            renderer.draw_figure(&picture, view, 0.0, all);
            let pixels = crate::viewer::tests::read_back(&renderer, &picture);
            let drawn = pixels.chunks_exact(4).filter(|p| p[3] != 0);
            let lit = drawn.clone().any(|p| p[..3] != [0; 3]);
            assert_eq!((drawn.count() > 0, lit), (true, known));
        }
    }
}
