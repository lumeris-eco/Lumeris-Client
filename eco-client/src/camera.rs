//! The camera in a map: it hangs behind a point on the player and follows it without delay.
//!
//! From eco.exe: distance and lens `0x8ba560`, limits `0x8ba190` and `0x8ba310`, target `0x8b6d10`, eye `0x8bae10`,
//! mouse `0x915880` and `0x915a10`, turning to a direction `0x8ba050`, entering a map `0x911850`, cameras of the
//! shadows `0x8b84b0` and `0x8bb5e0`. The limits are those of the file before it was patched.

use crate::walls;
use eco_assets::dgp::Wall;
use glam::camera::lh::{proj::directx, view::look_at_mat4};
use glam::{Mat4, Vec2, Vec3, Vec4Swizzles};
use std::f32::consts::{FRAC_PI_4, PI, TAU};

const TURN_SECONDS: f32 = 0.2;
const PER_PIXEL: f32 = 0.2 * PI / 180.0;
/// That the eye keeps to what is in its way.
const ROOM: f32 = 50.0;
/// Far enough for the sky.
const SKY_FAR: f32 = 300_000.0;

/// How far one sees, and how wide.
struct Lens {
    distance: f32,
    /// Across, in radians.
    angle: f32,
    near: f32,
    far: f32,
}

pub struct Camera {
    open_sky: bool,
    /// Under an open sky: how much farther than the nearest it goes, and how low it looks.
    reach: f32,
    low: f32,
    /// Eye and what it looks at, while a film has the camera.
    pub watched: Option<(Vec3, Vec3)>,
    yaw: f32,
    /// Where north is: another way where a dungeon turns its map.
    north: f32,
    pitch: f32,
    /// 0 is near, 1 far.
    zoom: f32,
    /// Where the picture turns from, and for how long it has.
    turn: Option<(f32, f32)>,
    /// Where the mouse was, while it drags the camera.
    drag: Option<(f32, f32)>,
    target: Vec3,
    /// How far an effect moves the eye to the right and up (`0x9a04e0`).
    pub shake: Vec2,
    /// Where the eye is and how far it looks down, if something is in its way.
    held: Option<(Vec3, f32)>,
}

impl Camera {
    /// As it is when an account's characters are shown (`0x8b95f0`).
    pub fn new() -> Self {
        Self {
            open_sky: false,
            reach: 1100.0,
            low: -0.349_065_87,
            watched: None,
            yaw: 0.0,
            north: 0.0,
            pitch: 20f32.to_radians(),
            zoom: 1.0,
            turn: None,
            drag: None,
            target: Vec3::Y * 75.0,
            shake: Vec2::ZERO,
            held: None,
        }
    }

    /// `open_sky` of the map. The direction stays from map to map.
    pub fn enter(&mut self, open_sky: bool) {
        self.open_sky = open_sky;
        (self.reach, self.low, self.watched) = (1100.0, -0.349_065_87, None);
        self.drag = None;
        self.held = None;
        self.tilt(0.0);
    }

    /// Modes 7 and 8, on the deck of a flying garden and in its house.
    pub fn board(&mut self, deck: bool) {
        self.enter(true);
        match deck {
            true => self.reach = 3200.0,
            false => self.low = 1f32.to_radians(),
        }
        self.tilt(0.0);
    }

    fn lens(&self) -> Lens {
        let z = self.zoom;
        match self.open_sky {
            false => Lens {
                distance: 3300.0 * z + 1000.0,
                angle: 0.418_879_03 - 0.069_813_17 * z,
                near: 400.0 * z + 100.0,
                far: 10_600.0 * z + 15_000.0,
            },
            true => Lens {
                distance: self.reach * z + 400.0,
                angle: FRAC_PI_4,
                near: 50.0,
                far: 50_000.0,
            },
        }
    }

    pub fn distance(&self) -> f32 {
        self.lens().distance
    }

    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    pub fn target(&self) -> Vec3 {
        self.target
    }

    /// The feet of the player, and how tall the box is that one clicks on.
    pub fn follow(&mut self, feet: Vec3, height: f32) {
        let part = if self.open_sky { 0.8 } else { 0.5 };
        self.target = feet + Vec3::Y * height * part;
    }

    pub fn update(&mut self, dt: f32) {
        self.turn = self
            .turn
            .map(|(from, time)| (from, time + dt))
            .filter(|&(_, time)| time < TURN_SECONDS);
    }

    fn tilt(&mut self, by: f32) {
        let (low, high) = match self.open_sky {
            false => (0.349_065_87, 1.293_157),
            true => (self.low, 1.553_343),
        };
        self.pitch = (self.pitch + by).clamp(low, high);
    }

    fn spin(&mut self, by: f32) {
        self.yaw = (self.yaw + by).rem_euclid(TAU);
    }

    /// Wheel, in notches; up goes away. It depends on the length of a frame, as in the client.
    pub fn zoom(&mut self, notches: f32, dt: f32) {
        self.zoom = (self.zoom + 2.0 * dt * notches).clamp(0.0, 1.0);
    }

    pub fn press(&mut self, at: (f32, f32)) {
        self.drag = Some(at);
    }

    pub fn release(&mut self) {
        self.drag = None;
    }

    /// The mouse moved; `zooming`: with Ctrl held.
    pub fn drag(&mut self, at: (f32, f32), zooming: bool, dt: f32) {
        let Some((x, y)) = self.drag.replace(at) else {
            self.drag = None;
            return;
        };
        self.spin((at.0 - x) * PER_PIXEL);
        let down = at.1 - y;
        if !zooming {
            self.tilt(down * PER_PIXEL);
        } else if down != 0.0 {
            self.zoom(-down.signum(), dt);
        }
    }

    /// Keys with Ctrl: around, up and down, away; each -1, 0 or 1.
    pub fn keys(&mut self, around: f32, up: f32, away: f32, dt: f32) {
        self.spin(around * 3.0 * dt);
        self.tilt(up * 2.0 * dt);
        self.zoom(away, dt);
    }

    pub fn north(&self) -> f32 {
        self.north
    }

    /// Another map is turned this way, and the camera with it (`0x8ba290`).
    pub fn set_north(&mut self, north: f32) {
        self.spin(north - self.north);
        self.north = north;
    }

    /// Looks north, or wherever `yaw` is.
    pub fn turn_to(&mut self, yaw: f32) {
        self.turn = Some((self.yaw, 0.0));
        self.yaw = yaw.rem_euclid(TAU);
    }

    /// Of the picture: it lags behind for a moment after a turn.
    fn shown_yaw(&self) -> f32 {
        let Some((from, time)) = self.turn else {
            return self.yaw;
        };
        let way = (self.yaw - from + PI).rem_euclid(TAU) - PI;
        from + way * time / TURN_SECONDS
    }

    /// Keeps the eye out of the ground and out of houses (`0x8b8a80`), once it is known where it looks.
    pub fn avoid(&mut self, walls: &[Wall]) {
        self.held = None;
        let place = self.steady();
        let (mut eye, right) = (place.w_axis.xyz(), place.x_axis.xyz());
        let away = (eye - self.target).normalize_or_zero();
        let first = walls::hit(walls, self.target, away, self.distance() + ROOM);
        if let Some(far) = first {
            eye = self.target + away * (far - ROOM);
        }
        for way in [-Vec3::Y, -right, right] {
            if let Some(far) = walls::hit(walls, eye, way, ROOM) {
                eye += way * (far - ROOM);
            }
        }
        // Close behind the head it looks level.
        let near = eye.distance(self.target);
        let pitch = match first {
            Some(_) if self.open_sky && self.pitch >= 0.0 && near < 400.0 => {
                self.pitch * ((near - 300.0) * 0.01).clamp(0.0, 1.0)
            }
            _ => self.pitch,
        };
        self.held = Some((eye, pitch));
    }

    /// Whatever is in the way, an effect still moves the eye.
    fn place(&self) -> Mat4 {
        self.steady() * Mat4::from_translation(self.shake.extend(0.0))
    }

    fn steady(&self) -> Mat4 {
        if let Some((eye, target)) = self.watched {
            return look_at_mat4(eye, target, Vec3::Y).inverse();
        }
        if let Some((eye, pitch)) = self.held {
            return Mat4::from_translation(eye)
                * Mat4::from_rotation_y(self.shown_yaw())
                * Mat4::from_rotation_x(pitch);
        }
        Mat4::from_translation(self.target)
            * Mat4::from_rotation_y(self.shown_yaw())
            * Mat4::from_rotation_x(self.pitch)
            * Mat4::from_translation(Vec3::new(0.0, 0.0, -self.distance()))
    }

    /// Its right, up and ahead are the first three columns.
    pub fn facing(&self) -> Mat4 {
        self.place()
    }

    pub fn eye(&self) -> Vec3 {
        self.place().w_axis.xyz()
    }

    fn projection(&self, aspect: f32, far: f32) -> Mat4 {
        let lens = self.lens();
        let down = 2.0 * ((lens.angle / 2.0).tan() / aspect).atan();
        directx::perspective(down, aspect, lens.near, far)
    }

    /// From the world to the picture, for a window of this shape, up to `far` or as far as the camera sees.
    pub fn matrix(&self, aspect: f32, far: Option<f32>) -> Mat4 {
        self.projection(aspect, far.unwrap_or(self.lens().far)) * self.place().inverse()
    }

    pub fn sky(&self, aspect: f32) -> Mat4 {
        self.matrix(aspect, Some(SKY_FAR))
    }

    /// The camera above the player that the shadows are seen from. `range`: up to where there are any.
    pub fn shadow(&self, feet: Vec3, aspect: f32, range: f32) -> Mat4 {
        let eye = self.eye();
        if self.open_sky {
            let range = range.min(5000.0);
            let part = ((feet.distance(eye) - 100.0) * 0.000_714_285_7).clamp(0.0, 1.0);
            let size = match range < 300.0 {
                true => 300.0,
                false => 300.0 + (range - 300.0) * part,
            };
            let ahead = ((feet - eye) * Vec3::new(1.0, 0.0, 1.0)).normalize_or_zero();
            let target = feet + ahead * (size * 0.5 - 1500.0).max(1.0);
            let above = target + Vec3::new(1.0, 1000.0, 0.0);
            let half = size / 2.0;
            let lens = directx::orthographic(-half, half, -half, half, 50.0, 10_000.0);
            return lens * look_at_mat4(above, target, Vec3::Y);
        }
        // High enough to see what the corners of the window see.
        let lens = self.lens();
        let back = self.matrix(aspect, None).inverse();
        let hit = |x: f32, y: f32| {
            let near = back.project_point3(Vec3::new(x, y, 0.0));
            let way = near - eye;
            near + way * ((feet.y - 100.0 - near.y) / way.y)
        };
        let across = hit(-1.0, 1.0).distance(hit(1.0, -1.0));
        let height = (0.5 * across / (lens.angle / 2.0).tan()).min(lens.far);
        let (sin, cos) = self.yaw.sin_cos();
        let above = feet + Vec3::new(cos, height, sin);
        self.projection(aspect, lens.far) * look_at_mat4(above, feet, Vec3::Y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASPECT: f32 = 4.0 / 3.0;

    fn camera(open_sky: bool, yaw: f32) -> Camera {
        let mut camera = Camera::new();
        camera.enter(open_sky);
        camera.yaw = yaw;
        camera.follow(Vec3::ZERO, 140.0);
        camera
    }

    #[test]
    fn sees_what_the_client_sees() {
        let quarter = PI / 2.0;
        let around = Vec3::new(100.0, 140.0, -50.0);
        for (open, yaw, point, x, y) in [
            (false, 0.0, Vec3::ZERO, 512.0, 428.173),
            (false, 0.0, Vec3::X * 100.0, 579.154, 428.173),
            (false, quarter, Vec3::Z * 100.0, 444.846, 428.173),
            (false, quarter / 2.0, around, 583.47, 331.529),
            (true, 0.0, Vec3::ZERO, 512.0, 468.568),
            (true, 0.0, Vec3::X * 100.0, 592.353, 468.568),
            (true, quarter / 2.0, around, 598.047, 352.845),
        ] {
            let at = camera(open, yaw).matrix(ASPECT, None).project_point3(point);
            let at = [(at.x + 1.0) * 512.0, (1.0 - at.y) * 384.0];
            assert!(
                (at[0] - x).abs() < 0.02 && (at[1] - y).abs() < 0.02,
                "{at:?}"
            );
        }
        let eye = camera(false, 0.0).eye();
        assert!(eye.distance(Vec3::new(0.0, 1540.687, -4040.678)) < 0.01);
    }

    #[test]
    fn shadows_are_seen_from_high_enough() {
        // The height is where the camera above stands: what the other matrix maps to the middle at depth 0.
        for (zoom, pitch, height) in [
            (0.0, 45f32, 1855.35),
            (0.0, 20.0, 4464.51),
            (1.0, 45.0, 6736.55),
            (1.0, 20.0, 13_319.82),
        ] {
            let mut camera = camera(false, 1.0);
            (camera.zoom, camera.pitch) = (zoom, pitch.to_radians());
            let shadow = camera.shadow(Vec3::ZERO, ASPECT, 3000.0);
            let feet = shadow * Vec3::ZERO.extend(1.0);
            assert!((feet.w - height).abs() < height * 0.001, "{}", feet.w);
        }
    }

    #[test]
    fn walls_stop_the_eye() {
        let square = |z: f32| {
            let [a, b, c] = [[-9e3, 9e3, z], [0.0, -9e3, z], [9e3, 9e3, z]];
            Wall {
                low: [-9e3, -9e3, z],
                high: [9e3, 9e3, z],
                triangles: vec![[a, b, c], [a, c, b]],
            }
        };
        let mut camera = camera(true, 0.0);
        camera.pitch = 0.0;
        camera.avoid(&[square(-1000.0)]);
        assert!(camera.eye().distance(Vec3::new(0.0, 112.0, -950.0)) < 0.1);
        camera.avoid(&[square(-1600.0)]);
        assert!(camera.eye().distance(Vec3::new(0.0, 112.0, -1500.0)) < 0.1);
        // It looks level when it is this near, and half as far down a bit further away.
        for (z, part) in [(-300.0, 0.0), (-400.0, 0.5)] {
            camera.pitch = 0.02;
            camera.avoid(&[square(z)]);
            let down = camera.place().z_axis.y.asin();
            assert!((down + 0.02 * part).abs() < 0.001, "{down}");
        }
        // An effect moves the eye from there, which does not count for the next frame.
        camera.pitch = 0.0;
        camera.shake = Vec2::new(3.0, 0.0);
        for _ in 0..2 {
            camera.avoid(&[square(-1000.0)]);
            assert!(camera.eye().distance(Vec3::new(3.0, 112.0, -950.0)) < 0.5);
        }
        camera.shake = Vec2::ZERO;
        camera.avoid(&[]);
        assert!((camera.eye().distance(camera.target) - 1500.0).abs() < 0.1);
    }

    #[test]
    fn on_board() {
        let mut camera = camera(false, 0.0);
        camera.board(true);
        assert_eq!(camera.distance(), 3600.0);
        camera.board(false);
        camera.tilt(-1.0);
        assert_eq!(
            (camera.distance(), camera.pitch),
            (1500.0, 1f32.to_radians())
        );
        let (eye, target) = (Vec3::new(3000.0, 1000.0, -5000.0), Vec3::Y * 140.0);
        camera.watched = Some((eye, target));
        let middle = camera.matrix(ASPECT, None).project_point3(target);
        assert!(camera.eye().distance(eye) < 0.1 && middle.truncate().length() < 1e-3);
        camera.enter(true);
        assert!(camera.watched.is_none() && camera.distance() == 1500.0);
    }

    #[test]
    fn mouse_and_limits() {
        let mut camera = camera(false, 0.0);
        camera.drag((50.0, 50.0), false, 0.1);
        assert_eq!(camera.yaw, 0.0, "nothing is held");
        camera.press((0.0, 0.0));
        camera.drag((-10.0, 1000.0), false, 0.1);
        assert!((camera.yaw - (TAU - 2f32.to_radians())).abs() < 1e-5);
        assert_eq!(camera.pitch, 1.293_157);
        camera.drag((-10.0, 990.0), true, 0.1);
        assert_eq!((camera.zoom, camera.distance()), (1.0, 4300.0));
        camera.zoom(-2.0, 0.1);
        assert!((camera.zoom - 0.6).abs() < 1e-5);
        camera.turn_to(0.0);
        camera.update(0.1);
        assert!((camera.shown_yaw() - (TAU - 1f32.to_radians())).abs() < 1e-4);
        camera.update(0.11);
        assert_eq!(camera.shown_yaw(), 0.0);
    }
}
