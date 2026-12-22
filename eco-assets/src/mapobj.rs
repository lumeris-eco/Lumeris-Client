//! `map/otl` and `map/mod` entries: the kinds of objects on a map and where they stand. They also close the cells they
//! stand on. Ported from `0x9768f0`, `0x977030`, `0x976610` and `0x976db0`; the text form is not in the game data.

use crate::map::Map;
use crate::mrb::Name;
use crate::read::{array, floats, text, u16_at, u32_at};
use std::collections::HashMap;

/// Most cells an object can stand on; the client has no more bits for them.
const MAX_CELLS: usize = 1024;

pub struct Kind {
    /// Cells it stands on, to the east and to the south.
    size: [i32; 2],
    /// Added to the direction, in radians.
    turn: f32,
    offset: [f32; 2],
    /// Which of its cells lies on the cell of the object.
    pivot: [i32; 2],
    flags: u32,
    pub model: Name,
    /// For each cell whether one can still walk there.
    open: Vec<bool>,
}

pub struct Object {
    pub id: u32,
    cell: (i32, i32),
    /// In steps of 45 degrees.
    direction: u8,
    /// Above the ground.
    lift: f32,
    pub kind: Name,
}

pub fn parse_kinds(bytes: &[u8]) -> Option<HashMap<Name, Kind>> {
    let count = u32_at(bytes, 0)? as usize;
    let (record, names) = match u32_at(bytes, 4)? {
        2 => (0x3b, 0x2a),
        3 => (0x1e, 0x12),
        _ => return None,
    };
    let mut kinds = HashMap::new();
    for r in bytes.get(8..)?.chunks_exact(record).take(count) {
        let [w, h] = array(r, 0)?.map(usize::from);
        let [px, py] = array(r, 12)?.map(i32::from);
        if w * h > MAX_CELLS {
            return None;
        }
        let at = |i: usize| Some(u32_at(r, names + i * 4)? as usize);
        let bits = bytes.get(at(2)?..)?.get(..(w * h).div_ceil(8))?;
        let kind = Kind {
            size: [w as i32, h as i32],
            turn: floats::<1>(r, 2)?[0],
            offset: [
                f32::from(u16_at(r, 8)? as i16),
                f32::from(u16_at(r, 10)? as i16),
            ],
            pivot: [px, py],
            flags: u32_at(r, 14)?,
            model: text(bytes, at(1)?)?,
            open: (0..w * h)
                .map(|i| bits[i / 8] >> (i % 8) & 1 != 0)
                .collect(),
        };
        kinds.insert(text(bytes, at(0)?)?, kind);
    }
    Some(kinds)
}

/// In the order of their ids, in which they close cells.
pub fn parse_objects(bytes: &[u8]) -> Option<Vec<Object>> {
    let count = u32_at(bytes, 0)? as usize;
    let (record, place, lift, kind) = match u32_at(bytes, 4)? {
        2 => (0x17, 8, 11, 0x13),
        3 => (0x67, 0x5c, 0x5f, 0x63),
        _ => return None,
    };
    let records = bytes.get(8..)?.chunks_exact(record);
    if records.len() < count {
        return None;
    }
    let mut objects = records
        .take(count)
        .map(|r| {
            let [x, y, direction] = array(r, place)?;
            Some(Object {
                id: u32_at(r, 0)?,
                cell: (x.into(), y.into()),
                direction,
                lift: floats::<1>(r, lift)?[0],
                kind: text(bytes, u32_at(r, kind)? as usize)?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    objects.sort_by_key(|o| o.id);
    Some(objects)
}

impl Kind {
    /// Drawn however far away it is.
    pub fn always(&self) -> bool {
        self.flags & 0x80 != 0
    }

    /// Never made transparent when it hides the player.
    pub fn solid(&self) -> bool {
        self.flags & 0x100 != 0
    }

    /// The direction for everything but the model itself.
    fn turned(&self, object: &Object) -> u8 {
        match self.flags & 0x40 {
            0 => object.direction,
            _ => 0,
        }
    }

    /// Where the object stands and its angle about y (`0x978770`, `0x8acbf0`).
    pub fn place(&self, object: &Object, map: &Map) -> ([f32; 3], f32) {
        let [ox, oz] = self.offset;
        let (dx, dz) = match self.turned(object) {
            2 => (oz, -ox),
            4 => (-ox, -oz),
            6 => (-oz, ox),
            _ => (ox, oz),
        };
        let (x, z) = map.centre(object.cell);
        let (x, z) = (x + dx, z + dz);
        let angle = f32::from(object.direction) * 45.0 * 0.017_453_292 + self.turn;
        ([x, map.ground(x, z) + object.lift, z], angle)
    }

    /// Closes and opens the cells below the object (`0x974e80`, `0x974d00`, `0x973b60`).
    pub fn close(&self, object: &Object, map: &mut Map) {
        let ([w, h], [px, py]) = (self.size, self.pivot);
        let (x, y) = object.cell;
        let turned = self.turned(object);
        let (left, top, across, down) = match turned {
            2 => (x - (h - py - 1), y - px, h, w),
            4 => (x - (w - px - 1), y - (h - py - 1), w, h),
            6 => (x - py, y - (w - px - 1), h, w),
            _ => (x - px, y - py, w, h),
        };
        // One that is not all on the map leaves everything as it is.
        if left < 0 || top < 0 || left + across > map.width || top + down > map.height {
            return;
        }
        for (row, column) in (0..down).flat_map(|r| (0..across).map(move |c| (r, c))) {
            let from = match turned {
                2 => (h - column - 1) * w + row,
                4 => w * h - (row * w + column) - 1,
                6 => (column + 1) * w - row - 1,
                _ => row * w + column,
            };
            let open = self.open.get(from as usize);
            if let (Some(&open), Some(cell)) = (open, map.cell_mut((left + column, top + row))) {
                cell.open = open;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::open;
    use crate::map::tests::{map, standable};

    #[test]
    fn objects_stand_and_close_cells() {
        for (id, kinds, objects, left) in
            [("10015000", 26, 578, 40769), ("10023000", 103, 702, 19328)]
        {
            let read = |kind: &str| {
                let name = format!("{id}.{kind}");
                open(&format!("map/{kind}")).read(name).unwrap().unwrap()
            };
            let (otl, placed) = (read("otl"), read("mod"));
            let mut map = map(id);
            let types = parse_kinds(&otl).unwrap();
            let all = parse_objects(&placed).unwrap();
            assert_eq!((types.len(), all.len()), (kinds, objects));
            for o in &all {
                types[&o.kind].close(o, &mut map);
            }
            assert_eq!(standable(&map), left);
            for n in 0..200 {
                let _ = (parse_kinds(&otl[..n]), parse_objects(&placed[..n])); // no panic
            }
            let place = |id: u32| {
                let o = all.iter().find(|o| o.id == id).unwrap();
                let (at, angle) = types[&o.kind].place(o, &map);
                (at, angle.to_degrees().round())
            };
            // Two doors that are each other's mirror image.
            match id {
                "10015000" => assert_eq!(place(50002), ([10350.0, 136.875, -2050.0], 0.0)),
                _ => {
                    assert_eq!(place(50540), ([-2915.0, 100.0, 4600.0], 270.0));
                    assert_eq!(place(50542), ([2915.0, 100.0, 4600.0], 90.0));
                }
            }
        }
    }
}
