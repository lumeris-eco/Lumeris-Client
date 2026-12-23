//! What is known about pieces of furniture, and how somebody sits on them.
//!
//! From eco.exe: a piece that appears `0x8d5a90`, what blocks the way `0x537500`, seats `0x9047d0`.

use crate::look::{Tables, cell, number};
use std::collections::HashMap;
use std::io::Result;

/// Of a seat, by its number (`0xcdab18`).
pub fn bone(seat: usize) -> String {
    match seat {
        0 => "s_chara".to_owned(),
        n => format!("s_chara{n}"),
    }
}

/// The motions of whoever sits on a partner or mount that stands there, by seat, 0 for no seat (`0x91d590`, `0x8fd8e0`).
/// None for real furniture.
pub fn saddles(item: u32, tables: &Tables) -> Option<[u32; 5]> {
    let row = tables.items.get(&item);
    let row = row.filter(|row| matches!(row.class, 0x56..=0x58))?;
    let [a, b, c, d] = row.seat_sets;
    Some([row.sets[0], a, b, c, d])
}

/// A row of `furniture.csv`.
#[derive(Default)]
pub struct Row {
    pub pict: u32,
    pub scale: f32,
    /// Not 0 for the few that never show a doll.
    pub kind: u32,
    /// It may lean, and hang above the ground.
    pub leans: bool,
    /// What can stand on it, see [`crate::placing::pile`].
    pub carries: u32,
    pub passable: bool,
    pub shadow: bool,
    pub motion: u16,
    /// What one does on each of its seats and what that is called, from `furniture_ride.csv`.
    pub seats: Vec<(u16, String)>,
}

type Table<'a> = &'a mut dyn FnMut(&str) -> Result<Vec<Vec<String>>>;

pub fn read(table: Table) -> Result<HashMap<u32, Row>> {
    let mut all = HashMap::new();
    for r in table("furniture.csv")? {
        let row = Row {
            pict: number(&r, 2),
            scale: cell(&r, 5).parse().unwrap_or(1.0),
            kind: number(&r, 6),
            leans: number(&r, 12) != 0,
            carries: number(&r, 13),
            passable: number(&r, 14) == 1,
            shadow: number(&r, 15) != 0,
            motion: number(&r, 16) as u16,
            seats: Vec::new(),
        };
        all.insert(number(&r, 0), row);
    }
    for r in table("furniture_ride.csv")? {
        let seats = (0..10).map(|n| (number(&r, 1 + 2 * n) as u16, cell(&r, 2 + 2 * n).to_owned()));
        all.entry(number(&r, 0)).or_default().seats = seats.collect();
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn furniture_and_its_seats() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let hammock = &tables.more.furniture[&31_157_700];
        assert_eq!(hammock.seats[0], (222, "Hammock".to_owned()));
        assert_eq!(
            hammock
                .seats
                .iter()
                .filter(|(motion, _)| *motion > 0)
                .count(),
            1
        );
        let mounts = tables.more.furniture.keys();
        let mounts: Vec<_> = mounts.filter_map(|item| saddles(*item, &tables)).collect();
        let ridden = mounts.iter().filter(|seats| seats[0] > 0).count();
        assert!(ridden > 100, "{ridden} of {}", mounts.len());
        // The dark dragon has a seat for its owner only.
        assert_eq!(saddles(10_052_309, &tables), Some([31, 0, 0, 0, 0]));
        assert_eq!(saddles(31_157_700, &tables), None);
        assert_eq!((bone(0), bone(9)), ("s_chara".into(), "s_chara9".into()));
    }
}
