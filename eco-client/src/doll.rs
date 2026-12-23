//! The figure in the large equipment window, and the elements below it.
//!
//! From eco.exe: the window `0x6bc5d0`, its two sizes `0x6c0920`, the camera `0x6bd7ec` and `0x6bfcd0`, turning `0x6bffd0`, drawing
//! `0x6bee40`, elements `0x6c0f10`.
//!
//! Not here: another book and rebirth, whose buttons only show for those who have them.

use crate::actor::{Actor, Body, Loader};
use crate::figure::{Canvas, Figure};
use crate::info::Texts;
use crate::look::Tables;
use crate::machine::{self, Machine};
use crate::stock::EQUIPMENT;
use crate::text::BROWN;
use crate::ui::{Art, Control, Desktop, Font, Kind, Painter, SIZE, Sheet, Sprite, caption};
use crate::values::Values;
use eco_assets::map::Map;
use eco_render::Renderer;
use glam::camera::lh::proj::directx;
use glam::{Mat4, Vec3};
use std::f32::consts::FRAC_PI_8;

const RESET: u16 = 0x60;
const MOTION: u16 = 0x61;
const NEARER: u16 = 0x62;
const FARTHER: u16 = 0x63;
/// They are no business of the figure (`0x6beae0`).
pub const EMOTIONS: u16 = 0x196E;
pub const SIGN: u16 = 0x196F;
pub const LOOKS: u16 = 0x197D;

/// The small window, and how much the large one adds.
const SMALL: (i32, i32) = (148, 308);
const MORE: (i32, i32) = (210, 80);
/// The figure is drawn here, and the middle of that is shown.
pub const CANVAS: (i32, i32) = (256, 256);
pub const SHOWN: [i32; 4] = [10, 25, 210, 275];
pub const ZOOM: f32 = 0.3;
/// The figure is never looked at from below.
pub const LEAST: f32 = 0.017_453_292;
/// Columns of the motion table that the button goes through (`0xae5858`).
pub const MOTIONS: [usize; 17] = [1, 2, 3, 4, 5, 6, 7, 9, 12, 13, 14, 15, 17, 18, 19, 20, 34];
/// The one with the most.
const BEST: u32 = 0xFF00_9999;

pub struct Doll {
    large: bool,
    /// It sticks to the right side of another window, so that it grows to the right.
    pub sticks: bool,
    figure: Figure,
    canvas: Canvas,
    motion: usize,
    /// Of a DEM.
    pub machine: Option<Machine>,
}

/// How a figure in a window is looked at. The right button turns it (`0x915a10`, `0x8ba310`).
pub struct View {
    pub zoom: f32,
    yaw: f32,
    /// How far it is looked at from above, more than at first.
    tilt: f32,
    /// Where the mouse was when it last turned the figure.
    drag: Option<(i32, i32)>,
    pub wheel: f32,
    /// How far what it looks at is moved, sideways and up.
    pub pan: (f32, f32),
}

impl View {
    pub fn new(zoom: f32) -> Self {
        Self {
            zoom,
            yaw: 0.0,
            tilt: 0.0,
            drag: None,
            wheel: 0.0,
            pan: (0.0, 0.0),
        }
    }

    pub fn press(&mut self, at: (i32, i32)) {
        self.drag = Some(at);
    }

    pub fn release(&mut self) {
        self.drag = None;
    }

    /// In radians.
    pub fn spin(&mut self, by: f32) {
        self.yaw += by;
    }

    /// In degrees.
    fn turn(&mut self, (x, y): (f32, f32), (pitch, least, _): (f32, f32, f32)) {
        self.yaw += x.to_radians();
        self.tilt = (self.tilt + y.to_radians()).clamp(least - pitch, 1.553_343 - pitch);
    }

    /// `held`: which way a button zooms. `pitch`: how it is looked at first; `degrees`: by a pixel.
    pub fn update(
        &mut self,
        dt: f32,
        held: f32,
        (x, y): (i32, i32),
        control: bool,
        (pitch, least, degrees): (f32, f32, f32),
    ) {
        let mut zoom = 3.0 * held + 5.0 * std::mem::take(&mut self.wheel);
        // The mouse is said to be at -1 when it has left the window.
        if let Some((x0, y0)) = self.drag.filter(|_| x != -1) {
            let by = |pixels: i32| pixels as f32 * degrees;
            self.turn((by(x - x0), 0.0), (pitch, least, degrees));
            if control {
                zoom -= 2.0 * (y - y0).signum() as f32;
            } else {
                self.turn((0.0, by(y - y0)), (pitch, least, degrees));
            }
            self.drag = Some((x, y));
        }
        self.zoom = (self.zoom + zoom * dt).clamp(0.0, 1.0);
    }

    /// From one side to the other it sees 45 degrees (`0x8bac80`).
    pub fn camera(&self, height: f32, pitch: f32, distance: f32, aspect: f32) -> Mat4 {
        let place = Mat4::from_translation(Vec3::new(self.pan.0, height + self.pan.1, 0.0))
            * Mat4::from_rotation_y(self.yaw)
            * Mat4::from_rotation_x(pitch + self.tilt)
            * Mat4::from_translation(Vec3::new(0.0, 0.0, -distance));
        let angle = 2.0 * (FRAC_PI_8.tan() / aspect).atan();
        directx::perspective(angle, aspect, 50.0, 50_000.0) * place.inverse()
    }
}

impl Default for Doll {
    fn default() -> Self {
        Self {
            large: false,
            sticks: false,
            figure: Figure::new(CANVAS, ZOOM),
            canvas: None,
            motion: 0,
            machine: None,
        }
    }
}

/// Titania are looked at from another height.
pub fn aim(titania: bool) -> (f32, f32) {
    match titania {
        true => (95.0, 0.0873),
        false => (80.0, 0.1745),
    }
}

pub fn distance(zoom: f32) -> f32 {
    150.0 + 200.0 * zoom
}

impl Doll {
    /// Whether the mouse is over the figure, or over the one that is so much lower.
    fn over(&self, lower: i32, desktop: &mut Desktop) -> bool {
        let (x, y) = desktop.cursor;
        if !self.large || desktop.under().is_none_or(|(id, _)| id != EQUIPMENT) {
            return false;
        }
        let at = desktop.window(EQUIPMENT).map_or((0, 0), |w| w.at);
        let [left, top, right, bottom] = SHOWN;
        (left..right).contains(&(x - at.0)) && (top..bottom).contains(&(y - at.1 - lower))
    }

    /// Of the large window.
    pub const WIDTH: i32 = SMALL.0 + MORE.0;

    pub fn is_large(&self) -> bool {
        self.large
    }

    /// As it was the last time.
    pub fn grow(&mut self, large: bool) {
        self.large = large;
    }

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
        if self.over(0, desktop) {
            self.figure.view.press(desktop.cursor);
        } else if self.over(machine::LOWER, desktop)
            && let Some(machine) = &mut self.machine
        {
            machine.figure.view.press(desktop.cursor);
        }
    }

    pub fn release(&mut self) {
        self.figure.view.release();
        if let Some(machine) = &mut self.machine {
            machine.figure.view.release();
        }
    }

    pub fn wheel(&mut self, up: f32, desktop: &mut Desktop) {
        if self.over(0, desktop) {
            self.figure.view.wheel = up;
        } else if self.over(machine::LOWER, desktop)
            && let Some(machine) = &mut self.machine
        {
            machine.figure.view.wheel = up;
        }
    }

    /// Whether the button was one of these.
    pub fn command(&mut self, control: u16) -> bool {
        match control {
            SIZE => self.large = !self.large,
            RESET => self.figure.view = View::new(ZOOM),
            MOTION => self.motion = (self.motion + 1) % MOTIONS.len(),
            NEARER | FARTHER => {}
            _ => return self.machine.as_mut().is_some_and(|m| m.command(control)),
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
        let rest = self.figure.actor.arrive(ticket, figure, renderer)?;
        match &mut self.machine {
            Some(machine) => machine.figure.actor.arrive(ticket, rest, renderer),
            None => Some(rest),
        }
    }

    pub fn update(
        &mut self,
        dt: f32,
        own: &Actor,
        control: bool,
        map: &Map,
        desktop: &mut Desktop,
        (tables, loader): (&Tables, &mut Loader),
    ) {
        if !self.large || desktop.window(EQUIPMENT).is_none() {
            return;
        }
        let held = match desktop.pressed() {
            Some((EQUIPMENT, NEARER)) => -1.0,
            Some((EQUIPMENT, FARTHER)) => 1.0,
            _ => 0.0,
        };
        let titania = matches!(&own.body, Some(Body::Person(who, _)) if who.race == 1);
        let limits = (aim(titania).1, LEAST, 0.5);
        let view = &mut self.figure.view;
        view.update(dt, held, desktop.cursor, control, limits);
        // A DEM is shown as a person here, whatever it is now.
        let person = self.machine.as_ref().map(|m| m.bodies[0].clone());
        let own = own.body.clone().map(|body| (body, own.set));
        if let Some((body, set)) = person.or(own) {
            self.figure.actor.set = set;
            self.figure.actor.idle = Some(tables.act(set, MOTIONS[self.motion]));
            self.figure.update(dt, body, map, tables, loader);
        }
        if let Some(machine) = &mut self.machine {
            machine.update(dt, control, map, desktop, (tables, loader));
        }
    }

    /// Draws the figure for the window. To be called before anything else is drawn.
    pub fn draw(&mut self, titania: bool, renderer: &Renderer, painter: &mut Painter) {
        if !self.large {
            return;
        }
        let ((height, pitch), distance) = (aim(titania), distance(self.figure.view.zoom));
        self.figure.draw(
            (height, pitch, distance),
            &mut self.canvas,
            renderer,
            painter,
        );
        if let Some(machine) = &mut self.machine {
            machine.draw(renderer, painter);
        }
    }

    /// Adds its part to the window, which has just been filled.
    pub fn prepare(&self, values: &Values, desktop: &mut Desktop, texts: &Texts) {
        desktop.places.folds.equipment = self.large;
        let Some(window) = desktop.window(EQUIPMENT) else {
            return;
        };
        let mut size = match self.large {
            true => (Self::WIDTH, SMALL.1 + MORE.1),
            false => SMALL,
        };
        // The bottom row, and the places for what is worn, are lower for a DEM (`0x6c0920`).
        let (mut bottom, mut slots) = (0, 0);
        if self.machine.is_some() {
            size.1 += if self.large { machine::LOWER } else { 205 };
            (bottom, slots) = (machine::LOWER, 20);
        }
        let wider = size.0 - window.size.0;
        // The right edge stays where it is, as a rule.
        if wider != 0 {
            window.at.0 -= if self.sticks { 0 } else { wider };
            for control in window.controls.iter_mut().filter(|c| !is_slot(c)) {
                control.rect[0] += wider;
                control.rect[2] += wider;
            }
        }
        window.size = size;
        window.art.clear();
        window.controls.push(caption(SIZE, size.0, 1, false));
        for slot in window.controls.iter_mut().filter(|c| is_slot(c)) {
            slot.rect[1] += slots;
            slot.rect[3] += slots;
        }
        if !self.large {
            window
                .art
                .extend(self.machine.iter().flat_map(|_| machine::labels(texts)));
            return;
        }
        for slot in window.controls.iter_mut().filter(|c| is_slot(c)) {
            slot.rect[0] += MORE.0;
            slot.rect[2] += MORE.0;
        }
        window.art.extend(self.figure.art(&self.canvas, SHOWN));
        if let Some(machine) = &self.machine {
            machine.prepare(window, texts);
        }
        let small = |at, text: String, color| Art::Text(Font::Small, at, text, color, false);
        for (at, name) in [
            ((30, 305), "TITLE"),
            ((30, 343), "WEAPON"),
            ((30, 363), "SHIELD"),
        ] {
            let text = texts.get(&format!("GAME_ELEMENT_WND_{name}")).to_owned();
            window.art.push(small((at.0, at.1 + bottom), text, BROWN));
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
            window.art.push(Art::Sprite(picture, (x, 323 + bottom)));
        }
        for (row, y) in values.elements.iter().zip([343 + bottom, 363 + bottom]) {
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
        for (id, x, sheet, from, tip) in [
            (EMOTIONS, 10, Sheet::Part40, (204, 34), "EMOTION"),
            (SIGN, 37, Sheet::Part40, (229, 34), "SIGN"),
            (LOOKS, 64, Sheet::Part43, (32, 0), "LOOKCHANGE"),
        ] {
            let button =
                Control::button(id, [x, 278 + bottom, 25, 25], sheet, from).looks([0, 1, 3, 2, 0]);
            let button = if id == LOOKS { button.across() } else { button };
            window.controls.push(Control {
                id: 0,
                rect: button.rect,
                kind: Kind::Tip(texts.get(&format!("GAME_EQUIP_{tip}")).to_owned()),
            });
            window.controls.push(button);
        }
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
            let (height, pitch) = aim(titania);
            let view = View::new(ZOOM).camera(height, pitch, distance(ZOOM), 1.0);
            let up = |y| view.project_point3(Vec3::new(0.0, y, 0.0)).y;
            // The middle of the body, and the head above it.
            let middle = if titania { 95.0 } else { 80.0 };
            assert!(up(middle).abs() < 0.001);
            assert!((0.3..1.0).contains(&up(140.0)), "{}", up(140.0));
        }
    }

    #[test]
    fn the_right_button_turns_the_figure() {
        let mut view = View::new(ZOOM);
        view.press((0, 0));
        view.update(0.1, 0.0, (180, -500), false, (0.1745, LEAST, 0.5));
        assert!((view.yaw - 4.0 * FRAC_PI_8).abs() < 0.001);
        assert!((view.tilt - (LEAST - 0.1745)).abs() < 0.001);
        view.update(0.1, 0.0, (180, -501), true, (0.1745, LEAST, 0.5));
        assert!((view.zoom - 0.5).abs() < 0.001);
        view.release();
        view.update(0.1, -1.0, (0, 0), false, (0.1745, LEAST, 0.5));
        assert!((view.zoom - 0.2).abs() < 0.001 && view.yaw > 1.5);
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
