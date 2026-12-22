//! `map/eef` entries: the effects that belong to a map, such as warps and lamps (`0x89bd30`).

use crate::mrb::Name;
use crate::read::{array, u16_at, u32_at};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub effect: u32,
    pub cell: (i32, i32),
    /// From the middle of the cell on the ground.
    pub offset: [f32; 3],
    /// Shown however far away it is.
    pub always: bool,
}

/// By name: the last one with a name counts. What is missing at the end of the file is 0, as in the client.
pub fn parse_eef(bytes: &[u8]) -> Option<BTreeMap<Name, Place>> {
    let size = match u32_at(bytes, 0)? {
        1 => 26,
        2 => 30,
        _ => return None,
    };
    let count = u32_at(bytes, 4).unwrap_or(0) as usize;
    let records = bytes.get(8..).unwrap_or_default().chunks(size).take(count);
    let places = records.map(|r| {
        let mut whole = [0; 30];
        whole[..r.len()].copy_from_slice(r);
        let short = |at| u16_at(&whole, at).map(|n| f32::from(n as i16));
        let name: [u8; 16] = array(&whole, 2)?;
        let name = name.split(|&b| b == 0).next()?.to_vec();
        let place = Place {
            effect: u32::try_from(u16_at(&whole, 0)? as i16).unwrap_or(0),
            cell: (whole[18].into(), whole[19].into()),
            offset: [short(20)?, short(22)?, short(24)?],
            always: u32_at(&whole, 26)? == 1,
        };
        Some((name, place))
    });
    places.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::{names, open};

    #[test]
    fn warps_and_lamps_of_all_maps() {
        let mut archive = open("map/eef");
        let places = parse_eef(&archive.read("10015000.eef").unwrap().unwrap()).unwrap();
        let warps = places.values().filter(|p| p.effect == 9003);
        let mut cells: Vec<_> = warps.map(|p| (p.cell, p.offset)).collect();
        cells.sort_by_key(|c| c.0);
        let there = [50.0, 0.0, -50.0];
        let expected = [(0, 119), (100, 254), (203, 254), (254, 75)].map(|c| (c, there));
        assert_eq!(cells, expected);
        let (mut files, mut count) = (0, 0);
        for name in names("map/eef") {
            let bytes = archive.read(&name).unwrap().unwrap();
            count += parse_eef(&bytes).unwrap().len();
            files += 1;
        }
        // 12,994 records, of which some have the name of a later one.
        assert_eq!((files, count), (703, 12_994));
    }
}
