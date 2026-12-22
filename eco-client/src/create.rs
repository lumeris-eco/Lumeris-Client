//! The character creation screen in 3D: its room, and one figure to dress or three races to choose from.
//!
//! From eco.exe: camera `0x664460`, places `0x6606b0`, looks `0x663910` and `0x663850`, motions `0x6635c0`, turning
//! `0x6641d0` and `0x663480`, picking `0x663680`, shadows `0x6626e0`, drawing `0x65f880`.

use crate::character::{Character, Wardrobe};
use crate::select::{DISTANCE, projection, ray, shadow_view};
use eco_protocol::login;
use eco_render::{Drawable, Renderer, outline_width};
use glam::camera::lh::proj::directx;
use glam::{Mat4, Quat, Vec3};
use std::io::Result;

const ROOM: &str = "C_MAK_ROOM.TXT";
const ANGLE: f32 = 30.0;
/// Between two races next to each other.
const APART: f32 = 100.0;
const IDLE: &str = "111";
/// Of the race that is chosen.
const CHOSEN: &str = "113";

struct Figure {
    /// None if it could not be loaded.
    model: Option<(Character, Vec<Drawable>)>,
    at: Vec3,
    /// Radians; 0 faces the camera.
    turn: f32,
}

impl Figure {
    fn root(&self) -> Mat4 {
        Mat4::from_rotation_translation(Quat::from_rotation_y(self.turn), self.at)
    }
}

pub struct CreateScreen {
    room: Vec<Drawable>,
    figures: Vec<Figure>,
    /// 0 is near, 1 is far.
    zoom: f32,
}

/// Where the camera is and what it looks at.
fn camera(zoom: f32) -> (Vec3, Vec3) {
    let eye = Vec3::new(0.0, 100.0, -400.0 - 400.0 * zoom);
    (eye, Vec3::new(0.0, 70.0 + 50.0 * zoom, 0.0))
}

/// Tilts the other way than [`crate::select::eye_view`], as in the client.
fn view(zoom: f32) -> Mat4 {
    let (eye, target) = camera(zoom);
    let d = (eye - target).normalize();
    let (sin, cos) = (d.y * 0.5).sin_cos();
    let tilt = Quat::from_xyzw(d.z * sin, 0.0, -d.x * sin, cos).normalize();
    Mat4::from_rotation_translation(tilt, eye).inverse()
}

impl CreateScreen {
    pub fn open(wardrobe: &mut Wardrobe, renderer: &Renderer) -> Result<Self> {
        let model = wardrobe.room(ROOM)?;
        let room = model.upload(renderer);
        model.place(renderer, &room, Mat4::IDENTITY, 1.0);
        Ok(Self {
            room,
            figures: Vec::new(),
            zoom: 1.0,
        })
    }

    /// Shows these looks, each with the item ids it wears. `fresh`: nothing stays of how the last ones were turned and
    /// of the zoom.
    pub fn show(
        &mut self,
        wardrobe: &mut Wardrobe,
        looks: &[(login::Character, Vec<u32>)],
        fresh: bool,
        chosen: usize,
        renderer: &Renderer,
    ) {
        if fresh {
            self.zoom = 1.0;
        }
        let first = -APART * (looks.len() as f32 - 1.0) / 2.0;
        let figures = looks.iter().enumerate().map(|(i, (look, worn))| {
            let model = wardrobe
                .dress(look, worn)
                .inspect_err(|e| eprintln!("Karakter {i} tidak bisa digambar: {e}"))
                .ok();
            let before = self.figures.get(i).filter(|_| !fresh);
            Figure {
                model: model.map(|(mut character, _)| {
                    character.stand_in_box(look.race == 1);
                    let drawables = character.upload(renderer);
                    (character, drawables)
                }),
                at: Vec3::X * (first + APART * i as f32),
                turn: before.map_or(0.0, |f| f.turn),
            }
        });
        let figures = figures.collect();
        let before = std::mem::replace(&mut self.figures, figures);
        self.choose(chosen);
        if let ([figure], [old], false) = (&mut self.figures[..], &before[..], fresh)
            && let (Some((new, _)), Some((old, _))) = (&mut figure.model, &old.model)
        {
            new.keep_time(old);
        }
    }

    /// With three figures the chosen one waves.
    pub fn choose(&mut self, chosen: usize) {
        let several = self.figures.len() > 1;
        for (i, figure) in self.figures.iter_mut().enumerate() {
            if let Some((character, _)) = &mut figure.model {
                if several && i == chosen {
                    character.play(CHOSEN, 0.0);
                } else {
                    character.play(IDLE, 300.0);
                }
            }
        }
    }

    pub fn turn(&mut self, figure: usize, radians: f32) {
        if let Some(figure) = self.figures.get_mut(figure) {
            figure.turn += radians;
        }
    }

    /// One step of the wheel; away from the player is away from the figure.
    pub fn zoom(&mut self, up: f32) {
        self.zoom = (self.zoom + 0.1 * up.signum()).clamp(0.0, 1.0);
    }

    /// Gives the sounds of the motions.
    pub fn update(&mut self, dt: f32) -> Vec<u32> {
        let models = self.figures.iter_mut().filter_map(|f| f.model.as_mut());
        models.flat_map(|(c, _)| c.advance(dt)).collect()
    }

    /// The first figure under the cursor, not the nearest; see [`crate::select::SelectScreen::pick`].
    pub fn pick(&self, x: f32, y: f32, aspect: f32) -> Option<usize> {
        let direction = ray(projection(ANGLE, aspect), view(self.zoom), x, y);
        let (eye, _) = camera(self.zoom);
        let hit = |f: &Figure| {
            let model = f.model.as_ref();
            model.is_some_and(|(c, _)| c.hit(f.root(), eye, direction))
        };
        self.figures.iter().position(hit)
    }

    pub fn draw(&self, renderer: &Renderer, target: &wgpu::Texture) {
        for figure in &self.figures {
            if let Some((character, drawables)) = &figure.model {
                character.place(renderer, drawables, figure.root(), 1.0);
            }
        }
        let feet: Vec<Vec3> = self.figures.iter().map(|f| f.at).collect();
        let aspect = target.width() as f32 / target.height() as f32;
        let shadows = directx::orthographic(-150.0, 150.0, -150.0, 150.0, 50.0, 10000.0);
        let models = self.figures.iter().filter_map(|f| f.model.as_ref());
        renderer.draw(
            target,
            projection(ANGLE, aspect) * view(self.zoom),
            shadows * shadow_view(),
            outline_width(DISTANCE),
            &self.room,
            models.flat_map(|(_, drawables)| drawables),
            &feet,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Computed from the formula of the client, for a window 768 high.
    #[test]
    fn the_camera_tilts_as_in_the_client() {
        for (zoom, rows) in [(1.0, [574.5, 407.9, 240.5]), (0.0, [1016.3, 671.7, 336.1])] {
            for (y, row) in [0.0, 70.0, 140.0].into_iter().zip(rows) {
                let seen = projection(ANGLE, 4.0 / 3.0) * view(zoom);
                let p = seen.project_point3(Vec3::Y * y);
                assert!(((1.0 - p.y) / 2.0 * 768.0 - row).abs() < 0.2);
            }
        }
    }

    /// The middle of each figure's box is where the camera sees it.
    #[test]
    fn a_click_finds_the_race_under_it() {
        let mut wardrobe = Wardrobe::open(std::path::Path::new("../../data")).unwrap();
        let figures = (0..3).map(|i| {
            let mut character = wardrobe.empty_slot(&[]).unwrap();
            character.boxes.clear();
            character.stand_in_box(i == 1);
            Figure {
                model: Some((character, Vec::new())),
                at: Vec3::X * (APART * (i as f32 - 1.0)),
                turn: 0.5,
            }
        });
        let mut screen = CreateScreen {
            room: Vec::new(),
            figures: figures.collect(),
            zoom: 1.0,
        };
        let aspect = 4.0 / 3.0;
        for i in 0..3 {
            let middle = screen.figures[i].at + Vec3::Y * 80.0;
            let p = (projection(ANGLE, aspect) * view(1.0)).project_point3(middle);
            let (x, y) = ((p.x + 1.0) / 2.0, (1.0 - p.y) / 2.0);
            assert_eq!(screen.pick(x, y, aspect), Some(i));
        }
        assert_eq!(screen.pick(0.5, 0.02, aspect), None);
        for _ in 0..12 {
            screen.zoom(-1.0);
        }
        assert_eq!(camera(screen.zoom).0, Vec3::new(0.0, 100.0, -400.0));
    }
}
