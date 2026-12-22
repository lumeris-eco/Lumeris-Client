//! Text as the client draws it: one cell per character from a page of glyphs, no scaling. From eco.exe: glyphs
//! `0x994ea0`, drawing `0x9924b0`, measuring `0x994670`, cutting `0x9ab4f0`.
//!
//! Only the 14 pixel font of windows is here (font slots 2 and 3), which the client asks for by the name Meiryo.

use ab_glyph::{Font as _, FontVec, PxScale};
use eco_assets::tex::Texture;
use eco_render::ui::{TextureId, Ui};
use std::collections::HashMap;
use std::io::{Error, Result};

/// Where Meiryo may be, and what stands in for it on macOS.
const FONTS: [(&str, u32); 4] = [
    ("C:\\Windows\\Fonts\\meiryo.ttc", 0),
    ("/Library/Fonts/meiryo.ttc", 0),
    ("/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc", 0),
    ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
];
/// Height of a letter's box in pixels, and from one line to the next.
pub const LINE: i32 = 14;
/// Meiryo's ascent, and how much of a cell is drawn, at this size.
/// Guess: from memory of the font, not measured on Windows.
const ASCENT: i32 = 15;
const DRAWN: i32 = 17;
const PAGE: u32 = 512;
const CELL: u32 = 32;
const CELLS: usize = ((PAGE / CELL) * (PAGE / CELL)) as usize;

pub const BROWN: u32 = 0xFF86_411F;

/// A letter's place in the pages, and how far the next one is.
#[derive(Clone, Copy)]
struct Glyph {
    cell: usize,
    advance: i32,
}

pub struct Text {
    font: FontVec,
    scale: PxScale,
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
    pub fn open() -> Result<Self> {
        let font = FONTS.iter().find_map(|(path, index)| {
            FontVec::try_from_vec_and_index(std::fs::read(path).ok()?, *index).ok()
        });
        let font =
            font.ok_or_else(|| Error::other("font Meiryo atau Hiragino Sans tidak ditemukan"))?;
        let em = font.units_per_em().unwrap_or(1000.0);
        Ok(Self {
            // The size is that of the em square, ab_glyph wants the height from ascent to descent.
            scale: PxScale::from(LINE as f32 * font.height_unscaled() / em),
            font,
            pages: Vec::new(),
            glyphs: HashMap::new(),
        })
    }

    pub fn advance(&self, c: char) -> i32 {
        let em = self.font.units_per_em().unwrap_or(1000.0);
        let units = self.font.h_advance_unscaled(self.font.glyph_id(c));
        (units * LINE as f32 / em).round() as i32
    }

    /// Of one line.
    pub fn width(&self, line: &str) -> i32 {
        line.chars().map(|c| self.advance(c)).sum()
    }

    /// Width of the longest line, and height of all.
    pub fn size(&self, text: &str) -> (i32, i32) {
        let widths = text.split('\n').map(|line| self.width(line));
        let lines = text.split('\n').count() as i32;
        (widths.max().unwrap_or(0), lines * LINE)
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
        let outline = self
            .font
            .outline_glyph(self.font.glyph_id(c).with_scale(self.scale));
        if let Some(outline) = outline {
            let bounds = outline.px_bounds();
            // One up and to the left, the client's rule for Meiryo.
            let left = (bounds.min.x as i32 - 1).max(0);
            let top = (ASCENT + bounds.min.y as i32 - 1).max(0);
            outline.draw(|x, y, coverage| {
                let (x, y) = (left as u32 + x, top as u32 + y);
                if x < CELL && y < CELL {
                    bgra[((y * CELL + x) * 4 + 3) as usize] = opacity(coverage);
                }
            });
        }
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

    /// Of a cell in its page.
    fn place(cell: usize) -> (i32, i32) {
        let row = (PAGE / CELL) as usize;
        let at = |n: usize| (n * CELL as usize) as i32;
        (at(cell % row), at(cell % CELLS / row))
    }

    /// `x`, `y` is the top left corner; `shadow` puts a darker copy under each letter.
    pub fn draw(&mut self, ui: &mut Ui, (x, y): (i32, i32), text: &str, color: u32, shadow: bool) {
        // The client never gives its brown text a shadow (`0x994900`).
        let shadow = shadow && color != BROWN;
        let (mut left, mut top) = (x, y - 1);
        for c in text.chars() {
            if c == '\n' {
                (left, top) = (x, top + LINE);
                continue;
            }
            let Glyph { cell, advance } = self.glyph(ui, c);
            let page = self.pages[cell / CELLS];
            let (u, v) = Self::place(cell);
            let from = [u, v + 1, u + advance, v + 1 + DRAWN];
            let to = [left, top, left + advance, top + DRAWN];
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
        let t = Text::open().unwrap();
        let w = t.width("Aragon");
        assert_eq!(t.shorten("Aragon", w + 9), "Aragon");
        let cut = t.shorten("Aragon", w + 8);
        assert!(cut.ends_with('…') && t.width(&cut) <= w, "{cut}");
        assert_eq!(t.size("a\nab"), (t.width("ab"), 2 * LINE));
    }
}
