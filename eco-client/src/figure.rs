//! A figure in a window that the mouse turns, for clothes to try on and for partners.
//!
//! From eco.exe: drawing it into a picture `0x8b95f0`, how large that is `0x808240` and `0x7420a0`, the camera `0x8bad50`, `0x8bac80`, `0x8ba310` and `0x915a10`.

use crate::actor::{Actor, Body, Kind, Loader};
use crate::doll::View;
use crate::look::Tables;
use crate::ui::{Art, Painter};
use crate::walk::Walker;
use eco_assets::map::Map;
use eco_protocol::map::Spot;
use eco_render::ui::TextureId;
use eco_render::{Renderer, outline_width};
use glam::{Mat4, Quat, Vec3};

/// What a figure is drawn into. The window keeps it for the next figure, as nothing takes it out of [`eco_render::ui::Ui`] again.
pub type Canvas = Option<(TextureId, wgpu::Texture)>;
/// How fast an arrow moves what is looked at, and how far (`0x745170`).
const SPEED: f32 = 300.0;
const FAR: f32 = 500.0;

pub struct Figure {
    pub actor: Actor,
    pub view: View,
    /// How large it is drawn, the middle of which is shown.
    size: (i32, i32),
    /// What is behind it.
    pub ground: u32,
}

impl Figure {
    /// `size`: how much of it is ever shown. It is drawn on the next powers of two.
    pub fn new((w, h): (i32, i32), zoom: f32) -> Self {
        let power = |n: i32| (n as u32).next_power_of_two() as i32;
        Self {
            actor: Actor::new(Kind::Player),
            view: View::new(zoom),
            size: (power(w), power(h)),
            ground: 0xFF10_1010,
        }
    }

    pub fn update(&mut self, dt: f32, body: Body, map: &Map, tables: &Tables, loader: &mut Loader) {
        self.actor.first = true;
        self.actor.dress(body, tables, loader);
        let spot = Spot {
            cell: (0, 0),
            direction: 0,
        };
        // It stands still, and makes no sound.
        self.actor.update(dt, &Walker::new(map, spot), 0, 1, tables);
    }

    /// `held`: a button that is held down, of nearer, farther, left, right, up and down (`0x745170`). `limits` are those of the view.
    pub fn steer(
        &mut self,
        dt: f32,
        held: Option<u16>,
        cursor: (i32, i32),
        control: bool,
        limits: (f32, f32, f32),
    ) {
        let (zoom, x, y) = match held {
            Some(0) => (-1.0, 0.0, 0.0),
            Some(1) => (1.0, 0.0, 0.0),
            Some(2) => (0.0, -1.0, 0.0),
            Some(3) => (0.0, 1.0, 0.0),
            Some(4) => (0.0, 0.0, 1.0),
            Some(5) => (0.0, 0.0, -1.0),
            _ => (0.0, 0.0, 0.0),
        };
        let pan = &mut self.view.pan;
        pan.0 = (pan.0 + x * SPEED * dt).clamp(-FAR, FAR);
        pan.1 = (pan.1 + y * SPEED * dt).clamp(-FAR, FAR);
        self.view.update(dt, zoom, cursor, control, limits);
    }

    pub fn size(&self) -> (i32, i32) {
        self.size
    }

    /// Draws what the painter has in its hands over the figure.
    pub fn finish(canvas: &Canvas, painter: &mut Painter) {
        if let Some((_, canvas)) = canvas {
            painter.ui.draw(canvas, 1);
        }
    }

    /// `camera`: height, pitch and distance.
    pub fn camera(&self, (height, pitch, distance): (f32, f32, f32)) -> Mat4 {
        let aspect = self.size.0 as f32 / self.size.1 as f32;
        self.view.camera(height, pitch, distance, aspect)
    }

    /// To be called before anything else is drawn. `camera`: height, pitch and distance.
    pub fn draw(
        &mut self,
        camera: (f32, f32, f32),
        canvas: &mut Canvas,
        renderer: &Renderer,
        painter: &mut Painter,
    ) {
        let ((w, h), view) = (self.size, self.camera(camera));
        let ui = &mut painter.ui;
        let canvas = canvas.get_or_insert_with(|| ui.canvas(w as u32, h as u32));
        ui.fill([0, 0, w, h], self.ground);
        ui.draw(&canvas.1, 1);
        if let Some((figure, _)) = self.actor.place(renderer, Vec3::ZERO, Quat::IDENTITY) {
            renderer.draw_figure(&canvas.1, view, outline_width(camera.2), figure);
        }
    }

    pub fn art(&self, canvas: &Canvas, place: [i32; 4]) -> Option<Art> {
        let ((w, h), (id, _)) = (self.size, canvas.as_ref()?);
        let [left, top, right, bottom] = place;
        let (x, y) = ((w - right + left) / 2, (h - bottom + top) / 2);
        Some(Art::Picture(*id, place, [x, y, w - x, h - y], !0))
    }
}
