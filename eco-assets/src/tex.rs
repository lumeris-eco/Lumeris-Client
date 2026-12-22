//! Textures. The entries are named `.tga`/`.bmp` but hold the client's own format. Ported from the loader at
//! `0x99d440`. Its format 3 (embedded DDS) never occurs in the game data and is not ported.

#[derive(Clone)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    /// Blue, green, red, alpha; first row on top; no padding.
    pub bgra: Vec<u8>,
}

/// The interface's pictures, which are PNG files outside the archives. Pure magenta is see-through (`0x99dcf0`).
pub fn parse_png(bytes: &[u8]) -> Option<Texture> {
    use png::Transformations;
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(Transformations::normalize_to_color8() | Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut bgra = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut bgra).ok()?;
    if info.color_type != png::ColorType::Rgba {
        return None;
    }
    for p in bgra.chunks_exact_mut(4) {
        p.swap(0, 2);
        if p == [255, 0, 255, 255] {
            p.fill(0);
        }
    }
    Some(Texture {
        width: info.width,
        height: info.height,
        bgra,
    })
}

/// The pictures of the loading screen: BMP files outside the archives, 24 bits. Pure magenta is see-through.
pub fn parse_bmp(bytes: &[u8]) -> Option<Texture> {
    let at = |at: usize| Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?));
    let (start, width, height) = (at(10)? as usize, at(18)?, at(22)?);
    // Planes and bits in a pixel, and no compression.
    if !bytes.starts_with(b"BM") || at(26)? != 24 << 16 | 1 || at(30)? != 0 || width == 0 {
        return None;
    }
    let row = usize::try_from(width).ok()?.checked_mul(3)?;
    let stride = row.checked_next_multiple_of(4)?;
    let size = stride.checked_mul(usize::try_from(height).ok()?)?;
    let rows = bytes.get(start..)?.get(..size)?;
    // The last row comes first.
    let pixels = rows
        .rchunks_exact(stride)
        .flat_map(|r| r[..row].chunks_exact(3));
    let bgra = pixels.flat_map(|p| match p {
        [255, 0, 255] => [0; 4],
        p => [p[0], p[1], p[2], 255],
    });
    Some(Texture {
        width,
        height,
        bgra: bgra.collect(),
    })
}

pub fn parse_texture(bytes: &[u8]) -> Option<Texture> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?));
    let size_at = |at: usize| u16_at(at).map(usize::from);
    let format = u16_at(0)?;
    let (width, height, tiles) = (size_at(4)?, size_at(6)?, size_at(8)?);
    let texel = match format {
        0 | 1 => 2,
        2 => 4,
        _ => return None,
    };
    let mut data = bytes.get(12 + 12 * tiles..)?;
    let mut bgra = vec![0; width * height * 4];
    for tile in 0..tiles {
        let t = 12 + 12 * tile;
        let (x, y, w, h) = (
            size_at(t)?,
            size_at(t + 2)?,
            size_at(t + 4)?,
            size_at(t + 6)?,
        );
        if x + w > width || y + h > height {
            return None;
        }
        let (pixels, rest) = data.split_at_checked(w * h * texel)?;
        data = rest;
        for (i, p) in pixels.chunks_exact(texel).enumerate() {
            let at = ((y + i / w) * width + x + i % w) * 4;
            let color = match *p {
                [lo, hi] => expand(format, u16::from_le_bytes([lo, hi])),
                [b, g, r, a] => [b, g, r, a],
                _ => return None,
            };
            bgra[at..at + 4].copy_from_slice(&color);
        }
    }
    data.is_empty().then_some(Texture {
        width: width as u32,
        height: height as u32,
        bgra,
    })
}

/// A1R5G5B5 (format 0) or A4R4G4B4 (format 1) to 8 bits per channel.
pub(crate) fn expand(format: u16, p: u16) -> [u8; 4] {
    if format == 0 {
        let c = |shift: u16| ((p >> shift & 31) * 255 / 31) as u8;
        [c(0), c(5), c(10), (p >> 15) as u8 * 255]
    } else {
        let c = |shift: u16| (p >> shift & 15) as u8 * 17;
        [c(0), c(4), c(8), c(12)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::open;

    #[test]
    fn emil_torso_texture() {
        let bytes = open("chara/tex").read("00_00_00_00.tga").unwrap().unwrap();
        let t = parse_texture(&bytes).unwrap();
        assert_eq!((t.width, t.height), (128, 256));
        assert_eq!(t.bgra[..4], [0x57, 0x70, 0xC2, 0xFF]);
        assert!(parse_texture(&bytes[..bytes.len() - 1]).is_none());
    }

    #[test]
    fn small_formats_and_tiles() {
        // 2x1 image in two 1x1 tiles, the right one first.
        let head = |format: u8| {
            let tile = |x: u8, size: u8| [x, 0, 0, 0, 1, 0, 1, 0, size, 0, 0, 0];
            let start = [format, 0, 0, 0, 2, 0, 1, 0, 2, 0, 0, 1];
            [start, tile(1, 2), tile(0, 2)].concat()
        };
        let t = |format, pixels: [u8; 4]| parse_texture(&[&head(format)[..], &pixels].concat());
        // red with alpha, then transparent blue
        let a = t(0, [0x00, 0xFC, 0x1F, 0x00]).unwrap();
        assert_eq!(a.bgra, [255, 0, 0, 0, 0, 0, 255, 255]);
        let b = t(1, [0x00, 0x8F, 0x0F, 0x00]).unwrap();
        assert_eq!(b.bgra, [255, 0, 0, 0, 0, 0, 255, 0x88]);
        assert!(t(3, [0; 4]).is_none());
    }
}
