//! The part that unfolds beside the texts of the own partner, and shows it saying one.
//!
//! From eco.exe: folding `0x5cd400` and `0x5d0610`, the camera `0x5cd350` and `0x5cf020`, the partner `0x5d0730`, trying a text `0x5ce7ff`, drawing `0x5ce9c0`.

use crate::actor::{Body, Loader};
use crate::balloon;
use crate::doll::View;
use crate::figure::{Canvas, Figure};
use crate::look::Tables;
use crate::talk_ui::TALK;
use crate::ui::{Art, Control, Desktop, Painter, Sheet, Sprite, Window};
use eco_assets::map::Map;
use eco_render::Renderer;
use glam::Vec3;

pub const TOGGLE: u16 = 0x2A9C;
pub const TEST: u16 = 0x2A99;
/// The buttons of the camera: the numbers that the client gives them are not known.
const RESET: u16 = 0x2AB0;
const STEER: u16 = 0x2AB1;

pub const MORE: i32 = 300;
const FIELD: [i32; 4] = [385, 25, 665, 280];
const PARTNER: u8 = 0x55;
const ZOOM: f32 = 0.3;
const HEIGHT: f32 = 125.0;
const PITCH: f32 = 0.1745;
const SECONDS: f32 = 3.0;

#[derive(Default)]
pub struct Preview {
    pub open: bool,
    figure: Option<Figure>,
    canvas: Canvas,
    /// What it says, and for how long yet.
    said: Option<(String, f32)>,
    /// From the settings: how much longer for each letter.
    pub letter: f32,
}

impl Preview {
    pub fn command(&mut self, control: u16, typed: &str) {
        match control {
            RESET => {
                if let Some(figure) = &mut self.figure {
                    figure.view = View::new(ZOOM);
                }
            }
            // Nothing takes the words out of what it says, but not the balloon away.
            TEST if typed.is_empty() => {
                self.said.iter_mut().for_each(|said| said.0.clear());
            }
            TEST => {
                let seconds = SECONDS + self.letter * typed.chars().count() as f32;
                self.said = Some((typed.to_owned(), seconds));
            }
            _ => {}
        }
    }

    pub fn figure(&mut self) -> Option<&mut Figure> {
        self.figure.as_mut()
    }

    pub fn over(&self, desktop: &mut Desktop) -> bool {
        let under = desktop.under().is_some_and(|(id, _)| id == TALK);
        let (x, y) = desktop.cursor;
        let at = desktop.window(TALK).map_or((0, 0), |w| w.at);
        under
            && self.open
            && self.figure.is_some()
            && crate::ui::inside(FIELD, (x - at.0, y - at.1))
    }

    /// `item`: the partner that is worn.
    pub fn update(
        &mut self,
        dt: f32,
        item: u32,
        control: bool,
        map: &Map,
        desktop: &mut Desktop,
        (tables, loader): (&Tables, &mut Loader),
    ) {
        if desktop.window(TALK).is_none() {
            *self = Self {
                canvas: self.canvas.take(),
                ..Default::default()
            };
            return;
        }
        self.said.iter_mut().for_each(|said| said.1 -= dt);
        self.said.take_if(|said| said.1 < 0.0);
        let row = tables.items.get(&item).filter(|r| r.class == PARTNER);
        let info = row.and_then(|r| tables.pets.partner(r.pet));
        let Some(info) = info else {
            self.figure = None;
            return;
        };
        let [left, top, right, bottom] = FIELD;
        let size = (right - left, bottom - top);
        let figure = self.figure.get_or_insert_with(|| Figure::new(size, ZOOM));
        let held = desktop.pressed().filter(|c| c.0 == TALK);
        let held = held.and_then(|c| c.1.checked_sub(STEER));
        figure.steer(dt, held, desktop.cursor, control, (PITCH, 0.0, 0.2));
        figure.actor.set = tables.partner_set(info.pict);
        figure.update(dt, Body::Creature(info.pict), map, tables, loader);
    }

    pub fn draw(&mut self, renderer: &Renderer, painter: &mut Painter) {
        let Some(figure) = self.figure.as_mut().filter(|_| self.open) else {
            return;
        };
        let camera = (HEIGHT, PITCH, 300.0 + 1200.0 * figure.view.zoom);
        figure.draw(camera, &mut self.canvas, renderer, painter);
        if let (Some((text, _)), Some(head)) = (&self.said, figure.actor.head()) {
            figure.balloon(camera, Vec3::Y * head, text, painter);
            Figure::finish(&self.canvas, painter);
        }
    }

    /// The figure is drawn anew all the time, unlike the rest of the window.
    pub fn prepare(&self, desktop: &mut Desktop) {
        let Some(window) = desktop.window(TALK) else {
            return;
        };
        window.art.retain(|art| !matches!(art, Art::Picture(..)));
        let figure = self.figure.as_ref().filter(|_| self.open);
        let picture = figure.and_then(|f| f.art(&self.canvas, FIELD));
        window.art.extend(picture);
    }

    /// What does not change.
    pub fn show(&self, window: &mut Window) {
        window.over.clear();
        if self.open {
            let [left, top, right, bottom] = FIELD;
            let line = Sprite(Sheet::Frames, [32, 84, 16, 16]);
            let remark = Sprite(Sheet::World02, [91, 82, 125, 14]);
            window.art.extend([
                Art::Stretch(line, [376, 16, 392, 319]),
                Art::Dark([left - 1, top - 1, right + 1, bottom + 1]),
            ]);
            window.over = vec![Art::Sprite(remark, (left + 30, bottom - 20))];
        }
    }

    /// Its buttons, and the one that unfolds it.
    pub fn controls(&self) -> Vec<Control> {
        let u = if self.open { 128 } else { 160 };
        let toggle = Control::button(TOGGLE, [340, 25, 16, 15], Sheet::Buttons, (u, 240));
        let mut controls = vec![toggle.looks([0, 0, 0, 1, 0]).across()];
        if !self.open {
            return controls;
        }
        let steer = [
            (605, 229, Sheet::Part06, (186, 51)),
            (631, 229, Sheet::Part06, (144, 51)),
            (605, 175, Sheet::Places, (42, 212)),
            (631, 175, Sheet::Places, (63, 212)),
            (618, 151, Sheet::Places, (0, 212)),
            (618, 199, Sheet::Places, (21, 212)),
        ];
        for (id, (x, y, sheet, from)) in (STEER..).zip(steer) {
            let button = Control::button(id, [x, y, 21, 22], sheet, from);
            controls.push(match sheet {
                Sheet::Places => button.looks([0, 1, 40, 41, 0]),
                _ => button,
            });
        }
        let reset = Control::button(RESET, [601, 257, 56, 16], Sheet::Wear, (0, 131));
        controls.push(reset.across());
        let test = Control::button(TEST, [570, 285, 93, 21], Sheet::Samples, (146, 0));
        controls.push(test.looks([0, 1, 2, 3, 0]));
        controls
    }
}

impl Figure {
    /// What it says, over its head. The edge of the picture cuts it.
    fn balloon(&self, camera: (f32, f32, f32), head: Vec3, text: &str, painter: &mut Painter) {
        let clip = self.camera(camera) * head.extend(1.0);
        if clip.w > 0.0 {
            let (w, h) = self.size();
            let x = (clip.x / clip.w + 1.0) / 2.0 * w as f32;
            let y = (1.0 - clip.y / clip.w) / 2.0 * h as f32;
            balloon::draw_speech(painter, (x as i32, y as i32), text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_tried() {
        let mut preview = Preview {
            letter: 0.5,
            ..Default::default()
        };
        preview.command(TEST, "");
        assert_eq!(preview.said, None);
        preview.command(TEST, "Hello");
        assert_eq!(preview.said, Some(("Hello".into(), 5.5)));
        preview.command(TEST, "");
        assert_eq!(preview.said, Some((String::new(), 5.5)));
        assert_eq!(preview.controls().len(), 1);
        preview.open = true;
        assert_eq!(preview.controls().len(), 9);
    }
}
