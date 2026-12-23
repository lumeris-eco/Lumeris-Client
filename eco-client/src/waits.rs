//! Whose way to stand and move a character has, and the two motions of the secure login.
//!
//! From eco.exe: the table `0x962380`, asking `0x81abb0`, the cells `0x8c2fd0` and `0x8c2eb0`, their pictures `0x6bb71b` and `0x6bb795`.

use crate::look::{cell, number};
use crate::words::Gesture;

/// The numbers that these have in the emotion window.
pub const FIRST: u32 = 10_000;
pub const SPECIAL: u32 = 21_000;
/// Between two requests, in seconds.
const PAUSE: f32 = 0.6;

/// A row of `motion_wait.csv`.
pub struct Wait {
    pub row: u16,
    /// A bit for each race that has it in the window.
    races: u32,
    picture: u32,
    /// Whose motions they are.
    pub race: u32,
}

/// The rows, and the same as cells of the emotion window. A cell has the number of its place, not of its row.
pub fn read(table: &[Vec<String>]) -> (Vec<Wait>, Vec<Gesture>) {
    let rows = table.iter().filter_map(|r| {
        let wait = Wait {
            row: cell(r, 0).parse().ok()?,
            races: (0..4).map(|i| (number(r, 1 + i) & 1) << i).sum(),
            picture: number(r, 6),
            race: number(r, 7),
        };
        Some((wait, cell(r, 5), [8, 9].map(|i| cell(r, i).to_owned())))
    });
    let cells = rows.zip(FIRST..);
    cells
        .map(|((wait, name, words), id)| (wait, Gesture::new(id, name, words, false)))
        .unzip()
}

/// Number, word, and whether it goes on.
const MOTIONS: [(u16, &str, bool); 2] = [(2088, "/dance1", true), (2089, "/backflip", false)];

pub fn special() -> impl Iterator<Item = Gesture> {
    let cell = |(id, (_, word, repeat)): (u32, (u16, &str, bool))| {
        Gesture::new(id, "", [word.to_owned(), String::new()], repeat)
    };
    (SPECIAL..).zip(MOTIONS).map(cell)
}

/// Number of such a motion, and whether it goes on.
pub fn motion(cell: u32) -> Option<(u16, bool)> {
    let one = MOTIONS.get(cell.checked_sub(SPECIAL)? as usize)?;
    Some((one.0, one.2))
}

/// What the windows have to know about the own character.
#[derive(Default)]
pub struct Waits {
    pub race: u32,
    /// Whose way it has chosen, none before it does.
    pub chosen: Option<u32>,
    /// The secure login is set.
    pub special: bool,
    /// When it asked last.
    asked: Option<f32>,
}

impl Waits {
    /// Whether the emotion window has this cell for it.
    pub fn offers(&self, waits: &[Wait], cell: u32) -> bool {
        let wait = self::cell_of(waits, cell);
        wait.is_none_or(|w| w.races >> self.race & 1 != 0)
    }

    /// The file of the picture, for the cells that have another one.
    pub fn picture(&self, waits: &[Wait], cell: u32) -> Option<String> {
        if let Some((motion, _)) = motion(cell) {
            return Some(match self.special {
                true => format!("EM_{motion}.TGA"),
                false => "EM_OTPex.TGA".to_owned(),
            });
        }
        let wait = self::cell_of(waits, cell)?;
        let on = if self.chosen == Some(wait.race) {
            "ON"
        } else {
            "OFF"
        };
        Some(format!("EM_{}_{on}.TGA", wait.picture))
    }

    /// Whether to ask for it at this time, or that it is too early.
    pub fn ask(&mut self, wait: &Wait, now: f32) -> Result<bool, &'static str> {
        if self.chosen == Some(wait.race) {
            return Ok(false);
        }
        if self.asked.is_some_and(|last| now <= last + PAUSE) {
            return Err("GAME_ACTCMD_CHANGE_ERR");
        }
        self.asked = Some(now);
        Ok(true)
    }
}

fn cell_of(waits: &[Wait], cell: u32) -> Option<&Wait> {
    waits.get(cell.checked_sub(FIRST)? as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::{Word, Words};
    use std::path::Path;

    #[test]
    fn everybody_has_other_cells() {
        let words = Words::open(Path::new("../../data")).unwrap();
        let shown = |race| {
            let own = Waits {
                race,
                ..Default::default()
            };
            let all = words.motions.iter().map(|g| g.id);
            let all = all.filter(|id| (FIRST..FIRST + 1000).contains(id));
            all.filter(|id| own.offers(&words.waits, *id)).collect()
        };
        let titania: Vec<u32> = shown(1);
        assert_eq!(titania, [10_000, 10_001, 10_002, 10_003]);
        let emil: Vec<u32> = shown(0);
        assert_eq!(emil, [10_000, 10_002, 10_003]);
        // The rest of the line does not matter, nor does the race.
        assert_eq!(words.meaning("/wait_dem now"), Some(Word::Wait(3)));
        assert_eq!(words.meaning("/wait_taitania"), Some(Word::Wait(1)));
        assert_eq!(words.meaning("/dance1"), Some(Word::Special(2088, true)));
        assert_eq!(words.meaning("/backflip"), Some(Word::Special(2089, false)));
        let ids: Vec<u32> = words.motions.iter().map(|g| g.id).take(12).collect();
        assert_eq!((ids[4], ids[9], ids[10]), (20_000, 21_000, 21_001));
    }

    #[test]
    fn pictures_and_pauses() {
        let words = Words::open(Path::new("../../data")).unwrap();
        let mut own = Waits::default();
        let picture = |own: &Waits, id| own.picture(&words.waits, id);
        assert_eq!(picture(&own, 10_000).unwrap(), "EM_4501_OFF.TGA");
        assert_eq!(picture(&own, 21_000).unwrap(), "EM_OTPex.TGA");
        (own.chosen, own.special) = (Some(3), true);
        assert_eq!(picture(&own, 10_003).unwrap(), "EM_4504_ON.TGA");
        assert_eq!(picture(&own, 21_001).unwrap(), "EM_2089.TGA");
        assert_eq!(picture(&own, 113), None);
        let [emil, dem] = [&words.waits[0], &words.waits[3]];
        assert_eq!(own.ask(dem, 5.0), Ok(false));
        assert_eq!(own.ask(emil, 5.0), Ok(true));
        // The time is not moved on by a request that comes too early.
        assert!(own.ask(emil, 5.5).is_err());
        assert_eq!(own.ask(emil, 5.7), Ok(true));
    }
}
