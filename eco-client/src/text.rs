//! Text as the client draws it: one cell per character from a page of glyphs, no scaling. From eco.exe: glyphs
//! `0x994ea0`, drawing `0x9924b0`, measuring `0x994670`, cutting `0x9ab4f0`.
//!
//! Here are the 14 pixel font of windows (font slots 2 and 3) and the 12 pixel one of what is drawn by hand (slot 1). The
//! client asks for both by the name Meiryo. Without it (`0x5530d0`) it takes MS Gothic for all of them, and where that is
//! missing too, all letters are in black and white. What comes then is up to the system: Wine on a Mac gives Arial, whose
//! dots are those in pictures of the client there.

use crate::truetype::{Dots, Face};
use ab_glyph::{Font as _, FontVec, PxScale};
use eco_assets::tex::Texture;
use eco_render::ui::{TextureId, Ui};
use std::collections::HashMap;
use std::io::{Error, Result};

/// Where Meiryo may be.
const MEIRYO: [&str; 2] = [
    "C:\\Windows\\Fonts\\meiryo.ttc",
    "/Library/Fonts/meiryo.ttc",
];
/// What the system gives for MS Gothic where it has neither. On Windows this is a guess.
const ARIAL: [&str; 2] = [
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "C:\\Windows\\Fonts\\arial.ttf",
];
/// For the letters that Arial does not have. TODO: Wine takes them from a font of its own, so they look different
/// here; name that font once a computer without it matters.
const JAPANESE: [&str; 2] = [
    "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
];
/// Height of a letter's box in pixels, and from one line to the next, in windows.
pub const LINE: i32 = 14;
/// The same for the small font.
pub const SMALL: i32 = 12;
/// Of the smallest one (slot 0). TODO: beside Meiryo the client has the dots of MS Gothic there, this is smooth; add
/// those once that font is at hand.
pub const TINY: i32 = 10;
const PAGE: u32 = 512;
const CELL: u32 = 32;
const CELLS: usize = ((PAGE / CELL) * (PAGE / CELL)) as usize;

pub const BROWN: u32 = 0xFF86_411F;
/// Of what is written straight on a window.
pub const DARK_BROWN: u32 = 0xFF5A_280F;

/// A letter's place in the pages, and how far the next one is.
#[derive(Clone, Copy)]
struct Glyph {
    cell: usize,
    advance: i32,
}

pub struct Text {
    font: FontVec,
    /// In black and white. None with Meiryo.
    dots: Option<Face>,
    /// For what `font` does not have.
    other: Option<FontVec>,
    line: i32,
    /// The font's ascent, and how much of a cell is drawn, at this size.
    ascent: i32,
    drawn: i32,
    pages: Vec<TextureId>,
    glyphs: HashMap<char, Glyph>,
}

/// Opacity of a pixel that is covered for `coverage`, 0 to 1: 16 steps, the middle ones a bit stronger.
fn opacity(coverage: f32) -> u8 {
    let level = ((coverage.clamp(0.0, 1.0) * 64.0).round() as u32 * 15) >> 6;
    let level = if level > 4 {
        (level + 2).min(15)
    } else {
        level
    };
    level as u8 * 17
}

impl Text {
    /// `line` is [`LINE`], [`SMALL`] or [`TINY`].
    pub fn open(line: i32) -> Result<Self> {
        let read = |paths: &[&str]| paths.iter().find_map(|path| std::fs::read(path).ok());
        let open = |data| FontVec::try_from_vec_and_index(data, 0).ok();
        let (font, dots) = match read(&MEIRYO).and_then(open) {
            Some(font) => (Some(font), None),
            None => {
                let data = read(&ARIAL);
                let dots = data.clone().and_then(|data| Face::open(data, line));
                (data.and_then(open), dots)
            }
        };
        let font = font.ok_or_else(|| Error::other("font Meiryo atau Arial tidak ditemukan"))?;
        let heights = dots.as_ref().and_then(Face::heights);
        let (ascent, drawn) = match (heights, line) {
            (Some((ascent, descent)), _) => (ascent, ascent + descent),
            // Guess: from memory of Meiryo, not measured on Windows.
            (_, TINY) => (11, 12),
            (_, SMALL) => (13, 14),
            _ => (15, 17),
        };
        Ok(Self {
            line,
            ascent,
            drawn,
            other: dots.as_ref().and_then(|_| read(&JAPANESE)).and_then(open),
            dots,
            font,
            pages: Vec::new(),
            glyphs: HashMap::new(),
        })
    }

    /// From one line to the next.
    pub fn line(&self) -> i32 {
        self.line
    }

    /// The font that has this letter.
    fn font(&self, c: char) -> &FontVec {
        let has = |font: &&FontVec| font.glyph_id(c).0 != 0;
        let other = self.other.as_ref().filter(has);
        other.filter(|_| !has(&&self.font)).unwrap_or(&self.font)
    }

    pub fn advance(&self, c: char) -> i32 {
        let font = self.font(c);
        let em = font.units_per_em().unwrap_or(1000.0);
        let units = font.h_advance_unscaled(font.glyph_id(c));
        (units * self.line as f32 / em).round() as i32
    }

    /// Of one line.
    pub fn width(&self, line: &str) -> i32 {
        line.chars().map(|c| self.advance(c)).sum()
    }

    /// Width of the longest line, and height of all.
    pub fn size(&self, text: &str) -> (i32, i32) {
        let widths = text.split('\n').map(|line| self.width(line));
        let lines = text.split('\n').count() as i32;
        (widths.max().unwrap_or(0), lines * self.line)
    }

    /// `line` with an ellipsis if it does not fit in a field of `width`.
    pub fn shorten(&self, line: &str, width: i32) -> String {
        let room = width - 8;
        if self.width(line) < room {
            return line.to_owned();
        }
        let mut left = room - self.advance('…');
        let fits = |c: &char| {
            left -= self.advance(*c);
            left >= 0
        };
        line.chars().take_while(fits).chain(['…']).collect()
    }

    /// As many letters of `line` as fit in `width`.
    pub fn cut<'a>(&self, line: &'a str, width: i32) -> &'a str {
        let mut left = width;
        let end = line.char_indices().find(|(_, c)| {
            left -= self.advance(*c);
            left < 0
        });
        &line[..end.map_or(line.len(), |(i, _)| i)]
    }

    /// Starts over with its pictures, which the [`Ui`] has forgotten.
    pub fn forget(&mut self) {
        self.pages.clear();
        self.glyphs.clear();
    }

    fn glyph(&mut self, ui: &mut Ui, c: char) -> Glyph {
        if let Some(glyph) = self.glyphs.get(&c) {
            return *glyph;
        }
        let cell = self.glyphs.len();
        if cell == self.pages.len() * CELLS {
            self.pages.push(ui.add(&Texture {
                width: PAGE,
                height: PAGE,
                bgra: vec![0; (PAGE * PAGE * 4) as usize],
            }));
        }
        let mut bgra = [255, 255, 255, 0].repeat((CELL * CELL) as usize);
        self.shape(c, |x, y, opacity| {
            let inside = 0..CELL as i32;
            if inside.contains(&x) && inside.contains(&y) {
                bgra[((y * CELL as i32 + x) * 4 + 3) as usize] = opacity;
            }
        });
        let (x, y) = Self::place(cell);
        let part = Texture {
            width: CELL,
            height: CELL,
            bgra,
        };
        ui.write(self.pages[cell / CELLS], x as u32, y as u32, &part);
        let glyph = Glyph {
            cell,
            advance: self.advance(c),
        };
        self.glyphs.insert(c, glyph);
        glyph
    }

    /// Calls `set` with the pixels of a letter, counted from the corner of its cell, and their opacity.
    fn shape(&self, c: char, mut set: impl FnMut(i32, i32, u8)) {
        let font = self.font(c);
        let id = font.glyph_id(c);
        if let Some(face) = self
            .dots
            .as_ref()
            .filter(|_| std::ptr::eq(font, &self.font))
        {
            let Dots { left, top, rows } = face.dots(id.0).unwrap_or_default();
            for (row, y) in rows.iter().zip(self.ascent - top..) {
                let on = row.iter().zip(left..).filter(|(on, _)| **on);
                on.for_each(|(_, x)| set(x, y, 255));
            }
            return;
        }
        // The size is that of the em square, ab_glyph wants the height from ascent to descent.
        let em = font.units_per_em().unwrap_or(1000.0);
        let scale = PxScale::from(self.line as f32 * font.height_unscaled() / em);
        let Some(outline) = font.outline_glyph(id.with_scale(scale)) else {
            return;
        };
        let bounds = outline.px_bounds();
        let (mut left, mut top) = (bounds.min.x as i32, self.ascent + bounds.min.y as i32);
        if self.dots.is_none() {
            // One up and to the left, the client's rule for Meiryo.
            (left, top) = ((left - 1).max(0), (top - 1).max(0));
        }
        outline.draw(|x, y, coverage| {
            let opacity = match self.dots {
                Some(_) => u8::from(coverage >= 0.5) * 255,
                None => opacity(coverage),
            };
            set(left + x as i32, top + y as i32, opacity);
        });
    }

    /// Of a cell in its page.
    fn place(cell: usize) -> (i32, i32) {
        let row = (PAGE / CELL) as usize;
        let at = |n: usize| (n * CELL as usize) as i32;
        (at(cell % row), at(cell % CELLS / row))
    }

    /// `x`, `y` is the top left corner; `shadow` puts a darker copy under each letter.
    pub fn draw(&mut self, ui: &mut Ui, (x, y): (i32, i32), text: &str, color: u32, shadow: bool) {
        // The client swaps these two for all text (`0x9924b0`).
        let color = match color {
            0xFFC0_C0C0 | 0xFFCF_C0C0 => DARK_BROWN,
            _ => color,
        };
        // The client never gives its brown text a shadow (`0x994900`).
        let shadow = shadow && color != BROWN && color != DARK_BROWN;
        // The other half of the rule for Meiryo.
        let up = i32::from(self.dots.is_none());
        let (mut left, mut top) = (x, y - up);
        for c in text.chars() {
            if c == '\n' {
                (left, top) = (x, top + self.line);
                continue;
            }
            let Glyph { cell, advance } = self.glyph(ui, c);
            let page = self.pages[cell / CELLS];
            let (u, v) = Self::place(cell);
            let from = [u, v + up, u + advance, v + up + self.drawn];
            let to = [left, top, left + advance, top + self.drawn];
            if shadow {
                ui.picture(page, to.map(|n| n + 1), from, color >> 1 & 0x7F00_0000);
            }
            ui.picture(page, to, from, color);
            left += advance;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opacity_follows_the_client() {
        for (level, alpha) in [
            (0, 0),
            (17, 51),
            (18, 68),
            (21, 68),
            (22, 119),
            (32, 153),
            (48, 221),
            (56, 255),
            (64, 255),
        ] {
            assert_eq!(opacity(level as f32 / 64.0), alpha, "{level}");
        }
    }

    #[test]
    fn long_text_is_cut() {
        let t = Text::open(LINE).unwrap();
        let w = t.width("Aragon");
        assert_eq!(t.shorten("Aragon", w + 9), "Aragon");
        let cut = t.shorten("Aragon", w + 8);
        assert!(cut.ends_with('…') && t.width(&cut) <= w, "{cut}");
        assert_eq!(t.cut("Aragon", t.width("Arag")), "Arag");
        assert_eq!(t.size("a\nab"), (t.width("ab"), 2 * LINE));
    }
}
