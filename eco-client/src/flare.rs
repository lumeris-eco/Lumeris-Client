//! The sun or the moon, and what its light does in the lens.
//!
//! From eco.exe: loading `0x8bd680`, drawing `0x8c0250` and `0x8c12b0`, what is in front of it `0x8bdd80`.

use crate::loading::random;
use crate::look::{cell, number};
use eco_assets::archive::Archive;
use eco_assets::table::parse_table;
use eco_assets::tex::{Texture, parse_texture};
use eco_render::material::Context;
use eco_render::{Drawable, Renderer};
use glam::{Mat4, Vec2, Vec3, Vec3Swizzles, Vec4Swizzles};
use std::io::Result;
use std::path::Path;

/// Pixels around the picture where the sun itself still shows.
const AROUND: f32 = 256.0;

struct Piece {
    /// On the line from the sun, 0, through the middle of the picture, 0.5.
    at: f32,
    /// In pixels.
    size: f32,
    alpha: f32,
    bgr: [u8; 3],
    flicker: usize,
    /// Behind the map, whatever hides the sun.
    always: bool,
    adds: bool,
    picture: Texture,
}

pub struct Flare {
    sun: Vec3,
    /// Over the whole picture.
    screen: Option<Piece>,
    pieces: Vec<Piece>,
}

/// What is between the eye and the sun.
#[derive(Clone, Copy, PartialEq)]
pub enum Between {
    Nothing,
    Objects,
    Ground,
}

fn color(row: &[String], from: usize) -> [u8; 3] {
    [2, 1, 0].map(|i| number(row, from + i).min(255) as u8)
}

fn float(row: &[String], i: usize) -> f32 {
    cell(row, i).parse().unwrap_or(0.0)
}

impl Flare {
    pub fn load(tables: &mut Archive, data: &Path, name: &[u8]) -> Result<Option<Self>> {
        let name = String::from_utf8_lossy(name);
        let Some(bytes) = tables.read(format!("{name}.csv"))? else {
            return Ok(None);
        };
        let rows = parse_table(&bytes);
        let mut rows = rows.iter().filter(|r| !cell(r, 0).is_empty());
        let Some(first) = rows.next() else {
            return Ok(None);
        };
        let mut pictures = Archive::open(&data.join("other/tex"))?;
        let mut picture = |name: &str| {
            let bytes = pictures.read(name).ok().flatten();
            bytes.and_then(|bytes| parse_texture(&bytes))
        };
        let screen = picture(cell(first, 0)).map(|picture| Piece {
            at: 0.5,
            size: 0.0,
            alpha: float(first, 1),
            bgr: color(first, 2),
            flicker: 0,
            always: false,
            adds: true,
            picture,
        });
        let pieces = rows.filter_map(|row| {
            Some(Piece {
                at: float(row, 0),
                size: float(row, 1),
                alpha: float(row, 2),
                bgr: color(row, 3),
                flicker: number(row, 6) as usize,
                always: number(row, 7) == 1,
                // No table of the client has "sub".
                adds: cell(row, 8) == "add",
                picture: picture(cell(row, 9))?,
            })
        });
        Ok(Some(Self {
            sun: Vec3::from([6, 7, 8].map(|i| float(first, i))),
            screen,
            pieces: pieces.collect(),
        }))
    }

    pub fn upload(&self, renderer: &Renderer) -> Shine {
        let upload = |piece: &Piece| {
            let context = Context::flat(None, false, piece.adds);
            renderer.flat(&piece.picture, &context, piece.bgr, 1)
        };
        Shine {
            screen: self.screen.as_ref().map(upload),
            pieces: self.pieces.iter().map(|p| (p.always, upload(p))).collect(),
        }
    }
}

/// A [`Flare`] that can be drawn.
pub struct Shine {
    screen: Option<Drawable>,
    pieces: Vec<(bool, Drawable)>,
}

/// Where a piece is, how large, and how solid. None if it does not show.
fn place(piece: &Piece, sun: Vec2, size: Vec2) -> Option<(Vec2, f32, f32)> {
    let to = size / 2.0 - sun;
    let length = to.length();
    let bright = (1.0 - length / (size.y / 2.0)).clamp(0.0, 1.0);
    let inside = |by: f32| {
        let (low, high) = (Vec2::splat(-by), size + by);
        sun.cmpge(low).all() && sun.cmple(high).all()
    };
    if !inside(if piece.always { AROUND } else { 0.0 }) {
        return None;
    }
    let (side, light) = match piece.always {
        true => (1.0, 1.0),
        false => (2.0 - length / (size.x / 2.0), bright),
    };
    let flicker = 255.0 - random(piece.flicker) as f32;
    let alpha = (flicker * piece.alpha * light).trunc().clamp(0.0, 255.0) / 255.0;
    Some((sun + to * 2.0 * piece.at, piece.size * side, alpha))
}

impl Shine {
    /// `view` is that of the sky, `size` the window. `between` is asked only if it matters.
    pub fn update(
        &mut self,
        flare: &Flare,
        view: Mat4,
        size: Vec2,
        (player, eye): (Vec3, Vec3),
        between: impl FnOnce(Vec3) -> Between,
        renderer: &Renderer,
    ) {
        let drawables = self.pieces.iter_mut().map(|(_, d)| d);
        for drawable in drawables.chain(&mut self.screen) {
            renderer.set_flat(drawable, &[]);
        }
        let ahead = |to: Vec3| (to - eye).xz().normalize_or_zero();
        let clip = view * flare.sun.extend(1.0);
        if ahead(player).dot(ahead(flare.sun)) < 0.0 || clip.w <= 0.0 {
            return;
        }
        let half = Vec2::new(size.x, -size.y) / 2.0;
        let sun = clip.xy() / clip.w * half + size / 2.0;
        let open = match sun.cmpge(Vec2::ZERO).all() && sun.cmple(size).all() {
            true => between(flare.sun - eye),
            false => Between::Ground,
        };
        // A plane right across the view, where a pixel is as large everywhere.
        let back = view.inverse();
        let point = |at: Vec2| back.project_point3(((at - size / 2.0) / half).extend(0.5));
        let middle = point(Vec2::ZERO);
        let (right, up) = (point(Vec2::X) - middle, middle - point(Vec2::Y));
        let show = |drawable: &mut Drawable, at: Vec2, (w, h): (f32, f32), alpha: f32| {
            let matrix = Mat4::from_cols(
                (right * w).extend(0.0),
                (up * h).extend(0.0),
                right.cross(up).normalize_or_zero().extend(0.0),
                point(at).extend(1.0),
            );
            renderer.set_flat(drawable, &[(matrix, alpha)]);
        };
        if let Some((piece, drawable)) = flare.screen.as_ref().zip(self.screen.as_mut())
            && open != Between::Ground
        {
            let bright = 1.0 - (size / 2.0 - sun).length() / (size.y / 2.0);
            // The client's greatest, 256, comes out as nothing right in the middle.
            let alpha = (piece.alpha * bright).trunc().clamp(0.0, 255.0) / 255.0;
            show(drawable, size / 2.0, (size.x, size.y), alpha);
        }
        for (piece, (_, drawable)) in flare.pieces.iter().zip(&mut self.pieces) {
            if (piece.always || open == Between::Nothing)
                && let Some((at, side, alpha)) = place(piece, sun, size)
            {
                show(drawable, at, (side, side), alpha);
            }
        }
    }

    /// Those behind the map, and those in front of it.
    pub fn layers(&self) -> [Vec<&Drawable>; 2] {
        let pieces = |always: bool| {
            let these = self.pieces.iter().filter(move |(a, _)| *a == always);
            these.map(|(_, drawable)| drawable)
        };
        let front = self.screen.iter().chain(pieces(false));
        [pieces(true).collect(), front.collect()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ghosts_are_on_a_line_through_the_middle() {
        let data = Path::new("../../data");
        let mut tables = Archive::open(&data.join("xls/table")).unwrap();
        let flare = Flare::load(&mut tables, data, b"lensflare")
            .unwrap()
            .unwrap();
        assert_eq!(flare.sun, Vec3::new(-20_000.0, 20_000.0, -20_000.0));
        assert_eq!((flare.pieces.len(), flare.screen.is_some()), (23, true));
        let size = Vec2::new(1024.0, 768.0);
        let sun = &flare.pieces[3];
        assert!(sun.always && sun.adds);
        let (at, side, alpha) = place(sun, Vec2::new(100.0, -50.0), size).unwrap();
        assert_eq!((at, side), (Vec2::new(100.0, -50.0), 192.0));
        assert!(alpha <= 0.85 && alpha > 0.77);
        let ghost = Piece {
            at: 1.0,
            always: false,
            ..flare.pieces.into_iter().last().unwrap()
        };
        assert!(place(&ghost, Vec2::new(100.0, -50.0), size).is_none());
        let (at, side, _) = place(&ghost, Vec2::new(512.0, 192.0), size).unwrap();
        assert_eq!(at, Vec2::new(512.0, 576.0));
        assert_eq!(side, 192.0 * (2.0 - 192.0 / 512.0));
        for name in ["eclipse", "NormalMoon", "galaxy", "hinode", "sunset2"] {
            let flare = Flare::load(&mut tables, data, name.as_bytes()).unwrap();
            assert!(flare.unwrap().pieces.iter().any(|p| p.always), "{name}");
        }
    }
}
