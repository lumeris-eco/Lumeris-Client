//! `map/dgp` entries: what the camera and the mouse meet in a map (`0x527ed0`, `0x5298b0`). The tree of the file is not
//! kept, only the box of each leaf.

use crate::read::{array, floats, u16_at, u32_at};

pub struct Wall {
    pub low: [f32; 3],
    pub high: [f32; 3],
    pub triangles: Vec<[[f32; 3]; 3]>,
}

fn mesh(bytes: &[u8]) -> Option<Vec<[[f32; 3]; 3]>> {
    let places = usize::from(u16_at(bytes, 20)?);
    let (corners, faces) = (u16_at(bytes, 32)?, u16_at(bytes, 34)?);
    let part = 48;
    let first_face = part + 8 * usize::from(corners);
    let first_place = first_face + 6 * usize::from(faces);
    let place = |face: usize, i: usize| {
        let corner = u16_at(bytes, first_face + 6 * face + 2 * i).filter(|&c| c < corners)?;
        let place = usize::from(u16_at(bytes, part + 8 * usize::from(corner))?);
        (place < places).then_some(())?;
        floats(bytes, first_place + 12 * place)
    };
    let faces = 0..usize::from(faces);
    faces
        .map(|f| Some([place(f, 0)?, place(f, 1)?, place(f, 2)?]))
        .collect()
}

pub fn parse_walls(bytes: &[u8]) -> Option<Vec<Wall>> {
    if !bytes.starts_with(b"DGP ") {
        return None;
    }
    let leaves = 8usize.checked_pow(array::<1>(bytes, 32)?[0].into())?;
    let mut at = 40 + leaves / 8;
    let mut walls = Vec::new();
    for _ in 0..u32_at(bytes, 36)? {
        let leaf = bytes.get(at..).filter(|b| b.starts_with(b"DXG "))?;
        let size = u32_at(leaf, 16)? as usize;
        at = at.checked_add(size)?.checked_add(20)?;
        let mut from = (u32_at(leaf, 20)? as usize).checked_add(24)?;
        let mut triangles = Vec::new();
        for _ in 0..u16_at(leaf, 12)? {
            let bytes = leaf.get(from..)?;
            triangles.extend(mesh(bytes)?);
            from = from
                .checked_add(u32_at(bytes, 4)? as usize)?
                .checked_add(8)?;
        }
        let ends = |start: f32, end: fn(f32, f32) -> f32| {
            let places = triangles.iter().flatten();
            places.fold([start; 3], |a, b| [0, 1, 2].map(|i| end(a[i], b[i])))
        };
        walls.push(Wall {
            low: ends(f32::INFINITY, f32::min),
            high: ends(f32::NEG_INFINITY, f32::max),
            triangles,
        });
    }
    Some(walls)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::{names, open};

    #[test]
    fn files_can_be_read() {
        let mut archive = open("map/dgp");
        let mut names = names("map/dgp");
        assert_eq!(names.len(), 488);
        names.sort_unstable();
        // All of them take half a minute.
        for name in names.iter().step_by(12) {
            let bytes = archive.read(name).unwrap().unwrap();
            let walls = parse_walls(&bytes).unwrap();
            let count: usize = walls.iter().map(|w| w.triangles.len()).sum();
            assert!((1_014..=53_563).contains(&count), "{count}");
            assert!(parse_walls(&bytes[..bytes.len() / 2]).is_none());
        }
    }
}
