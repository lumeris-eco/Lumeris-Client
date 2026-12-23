//! The mouse pointer, whose picture tells what a click would do.
//!
//! From eco.exe: the table `0xcd45a0`, which one it is `0x915610` and `0x8bc9f0`, its pictures `0x8bc3e0`.

use eco_assets::archive::Archive;
use eco_assets::spr::{Sprite, parse_sprite};
use eco_assets::tex::Texture;
use std::io::{Error, Result};
use std::path::Path;
use winit::window::{CustomCursor, CustomCursorSource};

pub const FIGHT: usize = 4;
pub const ITEM: usize = 5;
pub const TALK: usize = 6;
pub const WARP: usize = 8;
pub const CLOSED: usize = 9;
pub const PLAIN: usize = 10;

/// Rows: as usual, while the button that is held down leads the character, and while a skill or an item waits for
/// somebody, for a place, or for a warp.
pub const USUAL: usize = 0;
pub const LEADS: usize = 1;
pub const ON_SOMEBODY: usize = 2;
pub const ON_PLACE: usize = 3;
pub const ON_WARP: usize = 4;

/// By row and kind. The client has one more row, which nothing shows.
const PICTURES: [[&str; 11]; 5] = [
    [
        "03b", "00b", "00a", "00b", "02b", "03b", "01b", "00b", "06a", "00a", "00b",
    ],
    [
        "03b", "00b", "00a", "00c", "02b", "03b", "01b", "00c", "00a", "00a", "00c",
    ],
    [
        "04a", "04a", "04a", "04a", "04b", "04a", "04a", "04a", "04a", "04a", "04a",
    ],
    [
        "05a", "05a", "05a", "05b", "05b", "05a", "05a", "05b", "05a", "05a", "05b",
    ],
    [
        "06c", "06c", "06c", "06c", "06c", "06c", "06c", "06c", "06b", "06c", "06c",
    ],
];
const TICK: f32 = 0.033_333_335;

pub struct Pointer {
    /// In the order of [`PICTURES`].
    sprites: Vec<Sprite>,
    row: usize,
    kind: usize,
    seconds: f32,
    ticks: u32,
    /// Sprite and picture that are shown.
    shown: Option<(usize, usize)>,
}

impl Pointer {
    pub fn open(data: &Path) -> Result<Self> {
        let mut archive = Archive::open(&data.join("effect/effect"))?;
        let mut sprite = |name: &&str| {
            let file = format!("pointer_{name}.spr");
            let bytes = archive.read(&file)?;
            let sprite = bytes.and_then(|bytes| parse_sprite(&bytes));
            sprite.ok_or_else(|| Error::other(format!("{file} tidak bisa dibaca")))
        };
        Ok(Self {
            sprites: PICTURES
                .iter()
                .flatten()
                .map(&mut sprite)
                .collect::<Result<_>>()?,
            row: 0,
            kind: PLAIN,
            seconds: 0.0,
            ticks: 0,
            shown: None,
        })
    }

    /// Which picture is to be seen, if that is another one than before. Without a kind it stays.
    fn step(&mut self, dt: f32, row: usize, kind: Option<usize>) -> Option<(usize, usize)> {
        self.seconds += dt;
        if self.seconds >= TICK {
            self.seconds = 0.0;
            self.ticks = self.ticks.wrapping_add(1);
        }
        let kind = kind.unwrap_or(self.kind);
        if std::mem::replace(&mut self.kind, kind) != kind {
            (self.seconds, self.ticks) = (0.0, 0);
        }
        self.row = row;
        let sprite = self.row * PICTURES[0].len() + self.kind;
        let shown = (sprite, self.sprites.get(sprite)?.at(self.ticks));
        (self.shown.replace(shown) != Some(shown)).then_some(shown)
    }

    /// The one that is to be seen.
    pub fn picture(&self) -> Option<&Texture> {
        let (sprite, picture) = self.shown?;
        Some(&self.sprites.get(sprite)?.pictures.get(picture)?.1)
    }

    pub fn update(
        &mut self,
        dt: f32,
        row: usize,
        kind: Option<usize>,
    ) -> Option<CustomCursorSource> {
        self.step(dt, row, kind)?;
        let picture = self.picture()?;
        let mut rgba = picture.bgra.clone();
        rgba.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        let (width, height) = (picture.width as u16, picture.height as u16);
        CustomCursor::from_rgba(rgba, width, height, 0, 0).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_changes_and_moves() {
        let mut pointer = Pointer::open(Path::new("../../data")).unwrap();
        assert!(pointer.update(0.0, 0, Some(PLAIN)).is_some());
        assert!(pointer.update(0.01, 0, Some(PLAIN)).is_none());
        // The dagger has four pictures of three ticks.
        let mut seen = vec![pointer.step(0.0, 0, Some(TALK)).unwrap()];
        for _ in 0..12 {
            seen.extend(pointer.step(0.034, 0, None));
        }
        assert_eq!(seen, [(6, 0), (6, 1), (6, 2), (6, 3), (6, 0)]);
        assert_eq!(pointer.step(0.0, 1, Some(CLOSED)), Some((20, 0)));
        assert_eq!(pointer.step(0.0, 1, Some(CLOSED)), None);
        // A skill for a warp shows one only there.
        let mut on = |kind| pointer.step(0.0, ON_WARP, Some(kind)).unwrap().0;
        assert_eq!(
            [on(WARP), on(PLAIN)].map(|i| PICTURES[i / 11][i % 11]),
            ["06b", "06c"]
        );
    }
}
