//! The loading screen: a picture with a figure in front of it while the map loads.
//!
//! From eco.exe: the screen `0x920f30` and `0x920e10`, its window `0x756e90`, choosing `0x757880`, placing and drawing
//! `0x756fc0`, camera mode 0x17 of `0x8ba560`.

use crate::actor::Loader;
use crate::character::{Character, Wardrobe};
use crate::net::invalid;
use crate::ui::{Fade, Painter};
use eco_assets::tex::{Texture, parse_bmp};
use eco_render::ui::TextureId;
use eco_render::{Drawable, Renderer, outline_width};
use glam::camera::lh::proj::directx;
use glam::{Mat4, Quat, Vec3};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::Result;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

/// Everything but the words is drawn in this size and then stretched over the window.
const CANVAS: (u32, u32) = (2400, 1800);
const FADE_SECONDS: f32 = 0.3;
/// The figure's motions 1, 3, 4, 12, 6, 7, 26, 29, 30 and 34 (`0xb19ef4`).
const MOTIONS: [&str; 10] = [
    "111", "135", "331", "131", "121", "122", "341", "369", "370", "364",
];
/// What the camera looks at, and from how far.
const TARGET: Vec3 = Vec3::new(-140.0, 144.0, 0.0);
const DISTANCE: f32 = 550.0;
const YAW: f32 = -0.174_532_92;
const WHITE: u32 = 0xFFFF_FFFF;

pub fn random(below: usize) -> usize {
    let number = RandomState::new().build_hasher().finish() as usize;
    number.checked_rem(below).unwrap_or(0)
}

/// Always as if the window were 4:3: the canvas is.
fn camera() -> Mat4 {
    let aspect = CANVAS.0 as f32 / CANVAS.1 as f32;
    let down = 2.0 * ((45f32.to_radians() / 2.0).tan() / aspect).atan();
    let place = Mat4::from_translation(TARGET)
        * Mat4::from_rotation_y(YAW)
        * Mat4::from_translation(Vec3::new(0.0, 0.0, -DISTANCE));
    directx::perspective(down, aspect, 50.0, 50_000.0) * place.inverse()
}

/// Undoes the stretching of the canvas for the figure.
fn root(scale: f32, (width, height): (i32, i32)) -> Mat4 {
    let window = width.max(1) as f32 / height.max(1) as f32;
    let k = CANVAS.0 as f32 / CANVAS.1 as f32 / window;
    let scale = Vec3::new(scale * k, scale, scale * k);
    Mat4::from_scale_rotation_translation(scale, Quat::IDENTITY, Vec3::ZERO)
}

struct Figure {
    character: Character,
    drawables: Vec<Drawable>,
    scale: f32,
}

enum Phase {
    Showing,
    Loading,
    Hiding,
}

/// What the loading thread chooses the next loading screen from.
pub struct Wanted {
    folder: PathBuf,
    count: usize,
    /// The end of the names of pictures for this shape of the window.
    shape: &'static str,
}

/// The next loading screen.
#[derive(Default)]
pub struct Curtain {
    picture: Option<Texture>,
    figure: Option<(Character, f32)>,
}

impl Wanted {
    pub fn load(&self, wardrobe: Option<&mut Wardrobe>) -> Curtain {
        let number = match random(self.count) {
            0 => String::new(),
            n => format!("{n:02}"),
        };
        let name = format!("nowload_bgbase{number}{}.bmp", self.shape);
        let picture = read(&self.folder, &name);
        // Trial: loading_model.csv has a figure for each picture, but all of them are 0, for none.
        let motion = MOTIONS[random(MOTIONS.len())];
        let figure = wardrobe.and_then(|w| {
            let partner = w.partner(motion);
            let (mut character, scale) = partner.inspect_err(|e| eprintln!("Partner: {e}")).ok()?;
            character.play(motion, 0.0);
            Some((character, scale))
        });
        Curtain {
            picture: picture
                .inspect_err(|e| eprintln!("Gambar loading: {e}"))
                .ok(),
            figure,
        }
    }
}

pub struct Loading {
    folder: PathBuf,
    /// How many pictures to choose from.
    count: usize,
    canvas: (TextureId, wgpu::Texture),
    picture: (TextureId, (i32, i32)),
    logo: (TextureId, (i32, i32)),
    figure: Option<Figure>,
    /// Loaded ahead, for this shape, as it has to be there at once.
    next: Option<(&'static str, Receiver<Curtain>)>,
    phase: Phase,
    fade: Fade,
    /// A script wants it to end in white (`0x920e10`).
    pub white: bool,
    /// Getting ready took a while that must not count.
    fresh: bool,
}

fn read(folder: &Path, name: &str) -> Result<Texture> {
    let bytes = std::fs::read(folder.join(name))?;
    parse_bmp(&bytes).ok_or_else(|| invalid(format!("{name}: rusak")))
}

fn size(texture: &Texture) -> (i32, i32) {
    (texture.width as i32, texture.height as i32)
}

impl Loading {
    /// `count` is the text `GAME_LOADING_BG_NUM`.
    pub fn open(data: &Path, count: &str, painter: &mut Painter) -> Result<Self> {
        let folder = data.join("sprite/interface");
        let logo = read(&folder, "nowload_logo.bmp")?;
        let nothing = Texture {
            width: 1,
            height: 1,
            bgra: vec![0, 0, 0, 255],
        };
        Ok(Self {
            folder,
            count: count.trim().parse().unwrap_or(0).max(1),
            canvas: painter.ui.canvas(CANVAS.0, CANVAS.1),
            picture: (painter.ui.add_smooth(&nothing), (1, 1)),
            logo: (painter.ui.add(&logo), size(&logo)),
            figure: None,
            next: None,
            phase: Phase::Showing,
            fade: Fade::default(),
            white: false,
            fresh: true,
        })
    }

    /// Has the next one loaded, for a window of this size.
    pub fn prepare(&mut self, (width, height): (i32, i32), loader: &Loader) {
        let shape = match height <= (width as f32 * 0.5625) as i32 {
            true => "",
            false => "_1280_960",
        };
        if self.next.as_ref().is_none_or(|next| next.0 != shape) {
            let wanted = Wanted {
                folder: self.folder.clone(),
                count: self.count,
                shape,
            };
            self.next = Some((shape, loader.curtain(wanted)));
        }
    }

    #[cfg(test)]
    pub fn asked(&self) -> bool {
        self.next.is_some()
    }

    /// Starts to show it. `figure`: the setting `LoadingModel`.
    pub fn start(&mut self, figure: bool, painter: &mut Painter, renderer: &Renderer) {
        // When it is not there yet, the last picture comes once more.
        let next = self.next.take().and_then(|(_, next)| next.try_recv().ok());
        let next = next.unwrap_or_default();
        if let Some(picture) = next.picture {
            painter.ui.replace(self.picture.0, &picture);
            self.picture.1 = size(&picture);
        }
        let character = next.figure.filter(|_| figure);
        self.figure = character.map(|(character, scale)| Figure {
            drawables: character.upload(renderer),
            character,
            scale,
        });
        self.phase = Phase::Showing;
        self.fade.show_in(FADE_SECONDS);
        self.fresh = true;
    }

    /// `done`: everything is loaded. True once the screen is dark again after that.
    pub fn update(&mut self, dt: f32, done: bool) -> bool {
        let dt = if std::mem::take(&mut self.fresh) {
            0.0
        } else {
            dt
        };
        if let Some(figure) = &mut self.figure {
            figure.character.advance(dt);
        }
        self.fade.update(dt);
        match self.phase {
            Phase::Showing if !self.fade.running() => self.phase = Phase::Loading,
            Phase::Loading if done => {
                self.phase = Phase::Hiding;
                self.fade.cover_in(FADE_SECONDS);
                self.fade.white = self.white;
            }
            Phase::Hiding => return !self.fade.running(),
            _ => {}
        }
        false
    }

    pub fn draw(&self, painter: &mut Painter, renderer: &Renderer, (width, height): (i32, i32)) {
        let all = [0, 0, CANVAS.0 as i32, CANVAS.1 as i32];
        let (picture, (w, h)) = self.picture;
        painter.ui.picture(picture, all, [0, 0, w, h], WHITE);
        painter.ui.draw(&self.canvas.1, 1);
        if let Some(f) = &self.figure {
            let root = root(f.scale, (width, height));
            f.character.place(renderer, &f.drawables, root, 1.0);
            let outline = outline_width(DISTANCE);
            renderer.draw_figure(&self.canvas.1, camera(), outline, &f.drawables);
        }
        let window = [0, 0, width, height];
        painter.ui.picture(self.canvas.0, window, all, WHITE);
        let (logo, (w, h)) = self.logo;
        let corner = [width - w, height - h, width, height];
        painter.ui.picture(logo, corner, [0, 0, w, h], WHITE);
        self.fade.draw(painter, (width, height));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figure_stands_where_the_client_puts_it() {
        let pixel = |point: Vec3, window: (i32, i32)| {
            let at = (camera() * root(1.0, window)).project_point3(point);
            let part = |n: f32, all: i32| (n * 0.5 + 0.5) * all as f32;
            [part(at.x, window.0), part(-at.y, window.1)]
        };
        for (point, window, there) in [
            (Vec3::ZERO, (1024, 768), [836.19, 722.59]),
            (Vec3::Y * 100.0, (1024, 768), [836.19, 487.46]),
            (Vec3::ZERO, (1280, 720), [1045.23, 677.43]),
        ] {
            let here = pixel(point, window);
            let near = |i: usize| (here[i] - there[i]).abs() < 0.05;
            assert!(near(0) && near(1), "{here:?}, not {there:?}");
        }
    }
}
