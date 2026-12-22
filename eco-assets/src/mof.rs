//! `map/mof` entries: grass, flowers and other pieces that are only there to be seen (`0x8a15a0`, `0x972230`).

use crate::mrb::Name;
use crate::read::{floats, text, u32_at};

pub struct Piece {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    flags: u32,
}

impl Piece {
    /// Drawn however far away it is.
    pub fn always(&self) -> bool {
        self.flags & 1 != 0
    }

    /// Never made transparent when it hides the player.
    pub fn solid(&self) -> bool {
        self.flags & 2 != 0
    }
}

/// The pieces of each model.
pub fn parse_mof(bytes: &[u8]) -> Option<Vec<(Name, Vec<Piece>)>> {
    let (mut at, record) = match bytes {
        [b'M', b'O', b'F', b'v', b'e', b'r', b'1', ..] => (10, 28),
        [b'M', b'O', b'F', b'v', b'e', b'r', b'2', ..] => (10, 40),
        [3, ..] => (4, 44),
        _ => return None,
    };
    let count = u32_at(bytes, at)?;
    at += 4;
    let mut models = Vec::new();
    for _ in 0..count {
        let name = text(bytes, at)?;
        at += name.len() + 1;
        let size = (u32_at(bytes, at)? as usize).checked_mul(record)?;
        let records = bytes.get(at + 4..)?.get(..size)?;
        at += 4 + size;
        let pieces = records.chunks_exact(record).map(|r| {
            Some(Piece {
                position: floats(r, 0)?,
                rotation: floats(r, 12)?,
                scale: if record > 28 {
                    floats(r, 28)?
                } else {
                    [1.0; 3]
                },
                flags: if record > 40 { u32_at(r, 40)? } else { 0 },
            })
        });
        models.push((name, pieces.collect::<Option<_>>()?));
    }
    Some(models)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::open;
    use crate::map::tests::map;

    #[test]
    fn grass_grows_on_the_ground() {
        let mut archive = open("map/mof");
        let bytes = archive.read("10015000.mof").unwrap().unwrap();
        let models = parse_mof(&bytes).unwrap();
        let pieces: Vec<&Piece> = models.iter().flat_map(|(_, p)| p).collect();
        assert_eq!((models.len(), pieces.len()), (12, 2650));
        let map = map("10015000");
        for p in pieces {
            let [x, y, z] = p.position;
            assert!((y - map.ground(x, z)).abs() < 13.0);
        }
        for n in 0..bytes.len().min(3000) {
            assert!(parse_mof(&bytes[..n]).is_none());
        }
        let bytes = archive.read("10023000.mof").unwrap().unwrap();
        let count: usize = parse_mof(&bytes)
            .unwrap()
            .iter()
            .map(|(_, p)| p.len())
            .sum();
        assert_eq!(count, 255);
        // The only one of its version.
        assert!(parse_mof(&archive.read("30070000.mof").unwrap().unwrap()).is_some());
    }
}
