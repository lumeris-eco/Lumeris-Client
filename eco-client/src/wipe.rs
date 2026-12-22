//! Fades that come in from a side.
//!
//! From eco.exe: the picture for each frame `0x54bb20`, the patterns `0x54da20` to `0x54dd40`, and how far the round ones
//! go `0x4f6210`.

use eco_assets::tex::Texture;

pub const SIZE: usize = 256;

/// White, and as solid at each point as the fade is there. `covered` is how far it is, up to 1.
pub fn picture(pattern: u8, covered: f32) -> Texture {
    let on = covered * 511.0 - 255.0;
    let mut bgra = vec![255; SIZE * SIZE * 4];
    for (i, texel) in bgra.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % SIZE) as f32, (i / SIZE) as f32);
        texel[3] = (first(pattern, x, y) + on).clamp(0.0, 255.0) as u8;
    }
    Texture {
        width: SIZE as u32,
        height: SIZE as u32,
        bgra,
    }
}

/// Where it is dark first, up to 255.
fn first(pattern: u8, x: f32, y: f32) -> f32 {
    let side = SIZE as f32;
    let part = match pattern {
        1 => x,
        2 => side - x,
        3 => y,
        4 => side - y,
        5 => (x - y + side) / 2.0,
        6 => (2.0 * side - x - y) / 2.0,
        7 => (x + y) / 2.0,
        8 => (y - x + side) / 2.0,
        // From the middle to the corners.
        9 | 10 => {
            let far = (x - 128.0).hypot(y - 128.0) / 128f32.hypot(128.0);
            side * if pattern == 9 { 1.0 - far } else { far }
        }
        _ => 0.0,
    };
    part * 255.0 / side
}

/// The one that shows the screen again the way `pattern` covers it.
pub fn back(pattern: u8) -> u8 {
    match pattern {
        1..=4 | 9 | 10 => ((pattern - 1) ^ 1) + 1,
        5..=8 => 13 - pattern,
        _ => pattern,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_wipe_goes_from_nothing_to_all() {
        for pattern in 1..=10 {
            let solid = |covered| {
                let picture = picture(pattern, covered);
                picture.bgra.chunks(4).map(|t| t[3]).collect::<Vec<_>>()
            };
            assert!(solid(0.0).iter().all(|&a| a <= 1), "{pattern}");
            assert!(solid(1.0).iter().all(|&a| a == 255), "{pattern}");
            let half = solid(0.5);
            assert!(half.iter().any(|&a| a < 20) && half.iter().any(|&a| a > 235));
            assert_eq!(back(back(pattern)), pattern);
        }
        let row = picture(1, 0.5).bgra;
        assert!(row[3] < row[255 * 4 + 3]);
        assert_eq!([1, 3, 5, 6, 9].map(back), [2, 4, 8, 7, 10]);
    }
}
