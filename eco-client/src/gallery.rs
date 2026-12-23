//! Pictures that a script shows: one in a window of its own, and the face in the box at the bottom.
//!
//! From eco.exe: `0x721dd0`, `0x721f20` and `0x7213c0`, and the face `0x55f7b0`.

use crate::actor::Loader;
use crate::bottom;
use crate::event::TALK;
use crate::net::invalid;
use crate::ui::{Art, CLOSE, Desktop, Painter, Window, caption};
use eco_assets::archive::Archive;
use eco_assets::spr::parse_sprite;
use eco_assets::tex::{Texture, parse_bmp, parse_png, parse_texture};
use eco_render::ui::TextureId;
use std::io::Result;
use std::path::{Component, Path};

pub const WINDOW: u16 = 0xE06;
const CAPTION: i32 = 16;

/// Which picture, by its file.
#[derive(Clone, Debug, PartialEq)]
pub enum Picture {
    /// Below `data/sprite`.
    File(String),
    Face(String),
    /// For the window with the stamps.
    Stamp(String),
    /// Who speaks in a capture or a field of the story.
    Another(String),
    /// The first one of an effect.
    Effect(String),
    /// Of a map or a piece of one: the first file that there is.
    Map(Vec<String>),
}

impl Picture {
    pub fn load(&self, data: &Path) -> Result<Texture> {
        let (bytes, file) = match self {
            Self::File(file) => {
                let path = Path::new(file);
                // It comes from the server.
                if path
                    .components()
                    .any(|c| !matches!(c, Component::Normal(_)))
                {
                    return Err(invalid(format!("{file}: bukan di data/sprite")));
                }
                (Some(std::fs::read(data.join("sprite").join(path))?), file)
            }
            Self::Face(file) => {
                let mut archive = Archive::open(&data.join("sprite/facepict/facepict"))?;
                (archive.read(format!("{file}.png"))?, file)
            }
            Self::Stamp(file) => {
                let mut archive = Archive::open(&data.join("sprite/stamp/stamp"))?;
                (archive.read(file)?, file)
            }
            Self::Another(file) => {
                let mut archive = Archive::open(&data.join("sprite/another/facepict"))?;
                (archive.read(file)?, file)
            }
            Self::Effect(file) => {
                let mut archive = Archive::open(&data.join("effect/effect"))?;
                let sprite = archive.read(file)?.and_then(|b| parse_sprite(&b));
                let picture = sprite.and_then(|s| Some(s.pictures.into_iter().next()?.1));
                return picture.ok_or_else(|| invalid(format!("{file}: tidak ada atau rusak")));
            }
            Self::Map(files) => {
                let mut archive = Archive::open(&data.join("sprite/minimap/minimap"))?;
                let mut found = files.iter().map(|file| archive.read(file));
                let bytes = found.find_map(|r| r.transpose()).transpose()?;
                (
                    bytes,
                    files.first().ok_or_else(|| invalid("peta tanpa gambar"))?,
                )
            }
        };
        let picture = bytes.and_then(|b| parse_bmp(&b).or(parse_png(&b)).or(parse_texture(&b)));
        picture.ok_or_else(|| invalid(format!("{file}: tidak ada atau rusak")))
    }
}

/// One that is wanted, and then on the graphics card.
#[derive(Default)]
pub struct Shown {
    pub wanted: Option<Picture>,
    pub fresh: Option<Texture>,
    id: Option<TextureId>,
    size: Option<(i32, i32)>,
}

impl Shown {
    pub fn ask(&mut self, picture: Option<Picture>, loader: &Loader) {
        picture.iter().for_each(|p| loader.picture(p.clone()));
        (self.wanted, self.fresh, self.size) = (picture, None, None);
    }

    pub fn get(&mut self, painter: &mut Painter) -> Option<(TextureId, (i32, i32))> {
        if let Some(picture) = self.fresh.take() {
            self.size = Some((picture.width as i32, picture.height as i32));
            match self.id {
                Some(id) => painter.ui.replace(id, &picture),
                None => self.id = Some(painter.ui.add_smooth(&picture)),
            }
        }
        self.id.zip(self.size)
    }
}

#[derive(Default)]
pub struct Gallery {
    face: Shown,
    picture: Shown,
    /// Of the window: its size in parts of a hundred, and its title. None once it is open.
    frame: Option<([i32; 2], String)>,
}

/// Where it goes in a window of this size, and how large it is.
fn place(
    parts: [i32; 2],
    (w, h): (i32, i32),
    (width, height): (i32, i32),
) -> ((i32, i32), (i32, i32)) {
    let part = |part: i32, own: i32, all: i32| match part {
        1.. => (all as f32 * part as f32 * 0.01) as i32,
        _ => own,
    };
    let (w, h) = (part(parts[0], w, width), part(parts[1], h, height));
    (((width - w) / 2, (height - h) / 2), (w, h))
}

impl Gallery {
    pub fn open(&mut self, file: String, parts: [i32; 2], title: String, loader: &Loader) {
        self.picture.ask(Some(Picture::File(file)), loader);
        self.frame = Some((parts, title));
    }

    pub fn close(&mut self) {
        (self.picture.wanted, self.frame) = (None, None);
    }

    pub fn face(&mut self, file: Option<&String>, loader: &Loader) {
        let wanted = file.map(|file| Picture::Face(file.clone()));
        if self.face.wanted != wanted {
            self.face.ask(wanted, loader);
        }
    }

    /// Without its picture nothing shows.
    pub fn loaded(&mut self, which: Picture, picture: Option<Texture>) {
        for shown in [&mut self.face, &mut self.picture] {
            if shown.wanted.as_ref() == Some(&which) {
                shown.fresh = picture;
                return;
            }
        }
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, painter: &mut Painter) {
        if let Some((id, (w, h))) = self.face.get(painter)
            && let Some(window) = desktop.window(TALK)
        {
            let (left, bottom) = (bottom::FACE.0, window.size.1 - bottom::FACE.1);
            let to = [left, bottom - h, left + w, bottom];
            window.over = vec![Art::Picture(id, to, [0, 0, w, h], 0xFFFF_FFFF)];
        }
        if let Some((id, size)) = self.picture.get(painter)
            && let Some((parts, title)) = self.frame.take()
        {
            let (at, (w, h)) = place(parts, size, desktop.size);
            let to = [0, CAPTION, w, CAPTION + h];
            let from = [0, 0, size.0, size.1];
            desktop.open(Window {
                id: WINDOW,
                at,
                size: (w, h + CAPTION),
                title: Some(title),
                above: true,
                controls: vec![caption(CLOSE, w, 0, false)],
                over: vec![Art::Picture(id, to, from, 0xFFFF_FFFF)],
                ..Default::default()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_come_from_their_folder() {
        let data = Path::new("../../data");
        let load = |file: &str| Picture::File(file.into()).load(data);
        let picture = load("interface/pict001.bmp").unwrap();
        assert_eq!((picture.width, picture.height), (500, 350));
        assert!(load("interface/tutorial_01.png").is_ok());
        assert!(load("../Lang.ini").is_err() && load("/etc/hosts").is_err());
        let face = Picture::Face("BroTainy_1".into()).load(data).unwrap();
        assert_eq!((face.width, face.height), (112, 122));
        let desktop = (1024, 768);
        assert_eq!(place([0; 2], (500, 350), desktop), ((262, 209), (500, 350)));
        assert_eq!(
            place([50, 0], (500, 350), desktop),
            ((256, 209), (512, 350))
        );
    }
}
