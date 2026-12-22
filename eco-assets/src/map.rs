//! `map/map` entries (`%08d.map`): the cells of a map, which say where one can walk and how high the ground is. What
//! one sees of the ground is a model. Ported from `0x973790`; x is east, y up and z north, with the middle at 0.

use crate::read::{u16_at, u32_at};

/// Length of the side of a cell.
pub const CELL: f32 = 100.0;
const HEADER: usize = 0x31;
const RECORD: usize = 17;

#[derive(Debug, Clone, Copy)]
pub struct Cell {
    /// What happens to one who steps on it, 0 for nothing.
    pub event: i32,
    pub height: i16,
    flags: u32,
    /// No object stands in the way.
    pub open: bool,
}

pub struct Map {
    pub width: i32,
    pub height: i32,
    /// Row by row from the north-west corner.
    cells: Vec<Cell>,
}

pub fn parse_map(bytes: &[u8]) -> Option<Map> {
    let (width, height) = (u16_at(bytes, 0x24)?, u16_at(bytes, 0x26)?);
    let count = usize::from(width) * usize::from(height);
    let records = bytes.get(HEADER..HEADER + count * RECORD)?;
    let cells = records.chunks_exact(RECORD).map(|r| {
        Some(Cell {
            event: u32_at(r, 0)? as i32,
            height: (u16_at(r, 11)? as i16).wrapping_mul(5),
            flags: u32_at(r, 13)?,
            open: true,
        })
    });
    Some(Map {
        width: width.into(),
        height: height.into(),
        cells: cells.collect::<Option<_>>()?,
    })
}

impl Map {
    fn index(&self, (x, y): (i32, i32)) -> Option<usize> {
        let inside = (0..self.width).contains(&x) && (0..self.height).contains(&y);
        inside.then(|| (y * self.width + x) as usize)
    }

    pub fn cell(&self, at: (i32, i32)) -> Option<&Cell> {
        self.cells.get(self.index(at)?)
    }

    pub(crate) fn cell_mut(&mut self, at: (i32, i32)) -> Option<&mut Cell> {
        let i = self.index(at)?;
        self.cells.get_mut(i)
    }

    /// Half the size of the map in the world, to the east and to the north.
    pub fn half(&self) -> (f32, f32) {
        (self.width as f32 * 50.0, self.height as f32 * 50.0)
    }

    /// x and z of the middle of a cell (`0x53cab0`).
    pub fn centre(&self, (x, y): (i32, i32)) -> (f32, f32) {
        let (east, north) = self.half();
        (
            x as f32 * CELL + 50.0 - east,
            north - (y as f32 * CELL + 50.0),
        )
    }

    /// The cell of a place in the world, which may be outside the map (`0x53bbf0`).
    pub fn cell_at(&self, x: f32, z: f32) -> (i32, i32) {
        let (east, north) = self.half();
        let whole = |v: f32| (v * 100.0).trunc() * 0.01;
        (
            ((east + whole(x)) * 0.01) as i32,
            ((north - whole(z)) * 0.01) as i32,
        )
    }

    /// `0x973540`, `0x973590`.
    pub fn inside(&self, x: f32, z: f32) -> bool {
        let (east, north) = self.half();
        x.abs() <= east && z.abs() <= north
    }

    /// Whether one may stand on a cell (`0x8a2600`). For `moving` some cells are closed that a click still finds.
    pub fn stand(&self, at: (i32, i32), moving: bool) -> bool {
        self.cell(at)
            .is_some_and(|c| c.flags & 2 != 0 && c.open && !(moving && c.flags & 0x800_0000 != 0))
    }

    /// Height of the corner north-west of a cell: the mean of the cells around it, only of those one can walk on if
    /// there are any (`0x979810`).
    pub fn corner(&self, (x, y): (i32, i32)) -> f32 {
        let around = [(x - 1, y - 1), (x, y - 1), (x - 1, y), (x, y)];
        let cells = around.map(|at| self.cell(at));
        let any = cells.iter().flatten().any(|c| c.flags & 2 != 0);
        let used = cells.iter().flatten().filter(|c| !any || c.flags & 2 != 0);
        let (sum, count) = used.fold((0.0, 0.0), |(sum, n), c| {
            (sum + f32::from(c.height), n + 1.0)
        });
        if count > 0.0 { sum / count } else { 0.0 }
    }

    /// Height of the ground, 0 outside the map (`0x979b40`). A cell is two triangles.
    pub fn ground(&self, x: f32, z: f32) -> f32 {
        let at = self.cell_at(x, z);
        if self.cell(at).is_none() {
            return 0.0;
        }
        let (cx, cy) = at;
        let (mid_x, mid_z) = self.centre(at);
        let u = (x.trunc() - (mid_x - 50.0)) / CELL;
        let v = (mid_z + 50.0 - z.trunc()) / CELL;
        let [a, b, c, d] =
            [(cx, cy), (cx, cy + 1), (cx + 1, cy), (cx + 1, cy + 1)].map(|at| self.corner(at));
        match u + v <= 1.0 {
            true => a + u * (c - a) + v * (b - a),
            false => d + (1.0 - u) * (b - d) + (1.0 - v) * (c - d),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::archive::tests::open;

    pub fn map(id: &str) -> Map {
        let bytes = open("map/map").read(format!("{id}.map")).unwrap().unwrap();
        assert!(
            parse_map(&bytes[..bytes.len() - 1]).is_none() && parse_map(&bytes[..40]).is_none()
        );
        parse_map(&bytes).unwrap()
    }

    pub fn standable(map: &Map) -> usize {
        let all = (0..map.height).flat_map(|y| (0..map.width).map(move |x| (x, y)));
        all.filter(|&at| map.stand(at, true)).count()
    }

    #[test]
    fn cells_and_places_agree() {
        for (id, walkable) in [("10015000", 42271), ("10023000", 21214)] {
            let map = map(id);
            assert_eq!((map.width, map.height), (256, 256));
            assert_eq!(standable(&map), walkable);
            for at in (0..256).flat_map(|y| (0..256).map(move |x| (x, y))) {
                let (x, z) = map.centre(at);
                assert_eq!(map.cell_at(x, z), at);
            }
        }
    }

    #[test]
    fn the_ground_is_between_its_corners() {
        let map = map("10023000");
        assert_eq!(map.centre((128, 128)), (50.0, -50.0));
        assert_eq!(map.ground(20000.0, 0.0), 0.0);
        for at in [(127, 84), (126, 88), (60, 130)] {
            let (x, z) = map.centre(at);
            // The two triangles meet in the middle of the cell.
            let corners = [(0, 1), (1, 0)].map(|(i, j)| map.corner((at.0 + i, at.1 + j)));
            assert_eq!(map.ground(x, z), (corners[0] + corners[1]) / 2.0);
            assert_eq!(map.ground(x - 50.0, z + 50.0), map.corner(at));
        }
    }
}
