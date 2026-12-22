//! The figure in the large equipment window, and the elements below it.
//!
//! From eco.exe: the window `0x6bc5d0`, its two sizes `0x6c0920`, the camera `0x6bd7ec` and `0x6bfcd0`, turning `0x6bffd0`, drawing
//! `0x6bee40`, elements `0x6c0f10`.
//!
//! Not here: the buttons for emotions, signs, looks, another book and rebirth, and what a machine wears.

use crate::actor::{Actor, Kind as ActorKind, Loader};
use crate::info::Texts;
use crate::look::Tables;
use crate::stock::EQUIPMENT;
use crate::text::BROWN;
use crate::ui::{Art, Control, Desktop, Font, Kind, Painter, Sheet, Sprite};
use crate::values::Values;
use crate::walk::Walker;
use eco_assets::map::Map;
use eco_protocol::map::Spot;
use eco_render::ui::TextureId;
use eco_render::{Renderer, outline_width};
use glam::camera::lh::proj::directx;
use glam::{Mat4, Quat, Vec3};
use std::f32::consts::{FRAC_PI_4, PI};

const SIZE: u16 = 4;
const RESET: u16 = 0x60;
const MOTION: u16 = 0x61;
const NEARER: u16 = 0x62;
const FARTHER: u16 = 0x63;

/// The small window, and how much the large one adds.
const SMALL: (i32, i32) = (148, 308);
const MORE: (i32, i32) = (210, 80);
/// The figure is drawn here, and the middle of that is shown.
const CANVAS: u32 = 256;
const SHOWN: [i32; 4] = [10, 25, 210, 275];
const ZOOM: f32 = 0.3;
/// Columns of the motion table that the button goes through (`0xae5858`).
const MOTIONS: [usize; 17] = [1, 2, 3, 4, 5, 6, 7, 9, 12, 13, 14, 15, 17, 18, 19, 20, 34];
/// The one with the most.
const BEST: u32 = 0xFF00_9999;

pub struct Doll {
    large: bool,
    actor: Actor,
    canvas: Option<(TextureId, wgpu::Texture)>,
    motion: usize,
    zoom: f32,
    yaw: f32,
    /// Where the mouse was when it last turned the figure.
    drag: Option<i32>,
    wheel: f32,
}

impl Default for Doll {
    fn default() -> Self {
        Self {
            large: false,
            actor: Actor::new(ActorKind::Player),
            canvas: None,
            motion: 0,
            zoom: ZOOM,
            yaw: 0.0,
            drag: None,
            wheel: 0.0,
        }
    }
}

/// Titania are looked at from another height.
fn camera(zoom: f32, yaw: f32, titania: bool) -> Mat4 {
    let (y, pitch) = if titania {
        (95.0, 0.0873)
    } else {
        (80.0, 0.1745)
    };
    let place = Mat4::from_translation(Vec3::new(0.0, y, 0.0))
        * Mat4::from_rotation_y(yaw)
        * Mat4::from_rotation_x(pitch)
        * Mat4::from_translation(Vec3::new(0.0, 0.0, -distance(zoom)));
    directx::perspective(FRAC_PI_4, 1.0, 50.0, 50_000.0) * place.inverse()
}

fn distance(zoom: f32) -> f32 {
    150.0 + 200.0 * zoom
}

impl Doll {
    /// Whether the mouse is over the figure.
    fn over(&self, desktop: &mut Desktop) -> bool {
        let (x, y) = desktop.cursor;
        if !self.large || desktop.under().is_none_or(|(id, _)| id != EQUIPMENT) {
            return false;
        }
        let at = desktop.window(EQUIPMENT).map_or((0, 0), |w| w.at);
        let [left, top, right, bottom] = SHOWN;
        (left..right).contains(&(x - at.0)) && (top..bottom).contains(&(y - at.1))
    }

    /// Of the large window.
    pub const WIDTH: i32 = SMALL.0 + MORE.0;

    /// Shows the large window here.
    pub fn stand_at(&mut self, at: (i32, i32), desktop: &mut Desktop) {
        self.large = true;
        if let Some(window) = desktop.window(EQUIPMENT) {
            window.at = at;
            window.size = (Self::WIDTH, SMALL.1 + MORE.1);
        }
    }

    /// The right button turns the figure.
    pub fn press(&mut self, desktop: &mut Desktop) {
        self.drag = self.over(desktop).then_some(desktop.cursor.0);
    }

    pub fn release(&mut self) {
        self.drag = None;
    }

    pub fn wheel(&mut self, up: f32, desktop: &mut Desktop) {
        if self.over(desktop) {
            self.wheel = up;
        }
    }

    /// Whether the button was one of these.
    pub fn command(&mut self, control: u16) -> bool {
        match control {
            SIZE => self.large = !self.large,
            RESET => (self.zoom, self.yaw) = (ZOOM, 0.0),
            MOTION => self.motion = (self.motion + 1) % MOTIONS.len(),
            NEARER | FARTHER => {}
            _ => return false,
        }
        true
    }

    /// Takes the figure if it is this one's, or else gives it back.
    pub fn arrive(
        &mut self,
        ticket: u32,
        figure: std::io::Result<crate::character::Character>,
        renderer: &Renderer,
    ) -> Option<std::io::Result<crate::character::Character>> {
        self.actor.arrive(ticket, figure, renderer)
    }

    pub fn update(
        &mut self,
        dt: f32,
        own: &Actor,
        map: &Map,
        desktop: &mut Desktop,
        tables: &Tables,
        loader: &mut Loader,
    ) {
        let wheel = std::mem::take(&mut self.wheel);
        if !self.large || desktop.window(EQUIPMENT).is_none() {
            return;
        }
        let held = match desktop.pressed() {
            Some((EQUIPMENT, NEARER)) => -3.0,
            Some((EQUIPMENT, FARTHER)) => 3.0,
            _ => 0.0,
        };
        self.zoom = (self.zoom + (held + 5.0 * wheel) * dt).clamp(0.0, 1.0);
        let x = desktop.cursor.0;
        // The mouse is said to be at -1 when it has left the window.
        if let Some(from) = self.drag.filter(|_| x != -1) {
            // A guess: as fast as the camera of the map.
            self.yaw += (x - from) as f32 * 0.2 * PI / 180.0;
            self.drag = Some(x);
        }
        if let Some(body) = own.body.clone() {
            self.actor.set = own.set;
            self.actor.idle = Some(tables.act(own.set, MOTIONS[self.motion]));
            self.actor.dress(body, tables, loader);
        }
        let spot = Spot {
            cell: (0, 0),
            direction: 0,
        };
        // It stands still, and makes no sound.
        let still = Walker::new(map, spot);
        self.actor.update(dt, &still, 0, 1, tables);
    }

    /// Draws the figure for the window. To be called before anything else is drawn.
    pub fn draw(&mut self, titania: bool, renderer: &Renderer, painter: &mut Painter) {
        if !self.large {
            return;
        }
        let canvas = self
            .canvas
            .get_or_insert_with(|| painter.ui.canvas(CANVAS, CANVAS));
        let all = [0, 0, CANVAS as i32, CANVAS as i32];
        painter.ui.fill(all, 0xFF10_1010);
        painter.ui.draw(&canvas.1, 1);
        if let Some((figure, _)) = self.actor.place(renderer, Vec3::ZERO, Quat::IDENTITY) {
            let view = camera(self.zoom, self.yaw, titania);
            renderer.draw_figure(&canvas.1, view, outline_width(distance(self.zoom)), figure);
        }
    }

    /// Adds its part to the window, which has just been filled.
    pub fn prepare(&self, values: &Values, desktop: &mut Desktop, texts: &Texts) {
        let Some(window) = desktop.window(EQUIPMENT) else {
            return;
        };
        let size = match self.large {
            true => (Self::WIDTH, SMALL.1 + MORE.1),
            false => SMALL,
        };
        let wider = size.0 - window.size.0;
        // The right edge stays where it is.
        if wider != 0 {
            window.at.0 -= wider;
            window.size = size;
            for control in window.controls.iter_mut().filter(|c| !is_slot(c)) {
                control.rect[0] += wider;
                control.rect[2] += wider;
            }
        }
        window.art.clear();
        let caption = [size.0 - 28 - 25, -13, 24, 24];
        let toggle = Control::button(SIZE, caption, Sheet::Title, (208, 124));
        window.controls.push(toggle.looks([0, 1, 0, 3, 0]));
        if !self.large {
            return;
        }
        for slot in window.controls.iter_mut().filter(|c| is_slot(c)) {
            slot.rect[0] += MORE.0;
            slot.rect[2] += MORE.0;
        }
        if let Some((canvas, _)) = &self.canvas {
            let middle = [28, 3, 228, 253];
            window
                .art
                .push(Art::Picture(*canvas, SHOWN, middle, 0xFFFF_FFFF));
        }
        let small = |at, text: String, color| Art::Text(Font::Small, at, text, color, false);
        for (at, name) in [
            ((30, 305), "TITLE"),
            ((30, 343), "WEAPON"),
            ((30, 363), "SHIELD"),
        ] {
            let text = texts.get(&format!("GAME_ELEMENT_WND_{name}")).to_owned();
            window.art.push(small(at, text, BROWN));
        }
        let pictures = [
            (48, 244),
            (0, 220),
            (0, 232),
            (24, 220),
            (0, 244),
            (24, 232),
            (24, 244),
        ];
        for (x, (u, v)) in (79..).step_by(35).zip(pictures) {
            let picture = Sprite(Sheet::TalkButtons, [u, v, 24, 12]);
            window.art.push(Art::Sprite(picture, (x, 323)));
        }
        for (row, y) in values.elements.iter().zip([343, 363]) {
            let most = row.iter().max();
            let best = row.iter().position(|n| Some(n) == most);
            for (i, (n, x)) in row.iter().zip((88..).step_by(35)).enumerate() {
                let color = if Some(i) == best { BEST } else { BROWN };
                let text = Art::Text(Font::Usual, (x, y), n.to_string(), color, false);
                window.art.push(text);
            }
        }
        // All four pictures are side by side here, and below each other for the arrows.
        let wide = |id, at, v| Control::button(id, at, Sheet::Wear, (0, v)).across();
        let arrow = |id, x, u| Control::button(id, [x, 245, 21, 22], Sheet::Part06, (u, 51));
        window.controls.extend([
            wide(RESET, [16, 254, 56, 16], 131),
            wide(MOTION, [12, 230, 64, 18], 183),
            arrow(NEARER, 157, 186),
            arrow(FARTHER, 185, 144),
        ]);
    }
}

fn is_slot(control: &Control) -> bool {
    matches!(control.kind, Kind::Slot(_))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_figure_fits_the_picture() {
        for titania in [false, true] {
            let view = camera(ZOOM, 0.0, titania);
            let up = |y| view.project_point3(Vec3::new(0.0, y, 0.0)).y;
            // The middle of the body, and the head above it.
            let middle = if titania { 95.0 } else { 80.0 };
            assert!(up(middle).abs() < 0.001);
            assert!((0.3..1.0).contains(&up(140.0)), "{}", up(140.0));
        }
    }

    #[test]
    fn motions_go_round() {
        let mut doll = Doll::default();
        for _ in 0..MOTIONS.len() {
            assert!(doll.command(MOTION));
        }
        assert_eq!(doll.motion, 0);
        assert!(doll.command(SIZE) && doll.large && !doll.command(0x14));
    }
}
