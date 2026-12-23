//! What the character select window says about a character, `0x673db0`, with the game's own texts.

use crate::character::need;
use crate::look::{cell, number};
use crate::tryon::{Hair, Motion};
use eco_assets::archive::Archive;
use eco_assets::table::{parse_strings, parse_table};
use eco_protocol::login::Character;
use std::collections::HashMap;
use std::io::Result;
use std::path::Path;
use std::slice::from_mut;

/// `0x881e70`; -100 is DEM.
const JOBS: [(i32, &str); 51] = [
    (-100, "DEM"),
    (0, "NOVICE"),
    (1, "SWORDMAN"),
    (3, "BLADEMASTER"),
    (5, "BOUNTYHUNTER"),
    (7, "GLADIATOR"),
    (11, "FENCER"),
    (13, "KNIGHT"),
    (15, "DARKSTALKER"),
    (17, "GUARDIAN"),
    (21, "SCOUT"),
    (23, "ASSASSIN"),
    (25, "COMMAND"),
    (27, "ERASER"),
    (31, "ARCHER"),
    (33, "STRIKER"),
    (35, "GUNNER"),
    (37, "HAWKEYE"),
    (41, "WIZARD"),
    (43, "SORCERER"),
    (45, "SAGE"),
    (47, "FORCEMASTER"),
    (51, "SHAMAN"),
    (53, "ELEMENTER"),
    (55, "ENCHANTER"),
    (57, "ASTRALIST"),
    (61, "VATES"),
    (63, "DRUID"),
    (65, "BARD"),
    (67, "CARDINAL"),
    (71, "WARLOCK"),
    (73, "CABALIST"),
    (75, "NECROMANCER"),
    (77, "SOULTAKER"),
    (81, "TATARABE"),
    (83, "BLACKSMITH"),
    (85, "MACHINERY"),
    (87, "MAESTRO"),
    (91, "FARMASIST"),
    (93, "ALCHEMIST"),
    (95, "MARIONEST"),
    (97, "HARVEST"),
    (101, "RANGER"),
    (103, "EXPLORER"),
    (105, "TREASUREHUNTER"),
    (107, "STRIDER"),
    (111, "MERCHANT"),
    (113, "TRADER"),
    (115, "GAMBLER"),
    (117, "ROYALDEALER"),
    (120, "JOKER"),
];

pub struct Texts {
    strings: HashMap<String, String>,
    maps: HashMap<u32, String>,
    face_types: Vec<Vec<String>>,
    faces: Vec<Vec<String>>,
    /// By the item, with the gender that each is for: 2 is both.
    hair: HashMap<u32, Vec<(u32, Hair)>>,
    /// The motions that an item teaches.
    motions: HashMap<u32, Vec<Motion>>,
}

/// Name, race, gender, job, face, hair colour, levels, the other second job and its level, place, quests left.
pub type Fields = [String; 11];

impl Texts {
    pub fn open(data: &Path) -> Result<Self> {
        let mut archive = Archive::open(&data.join("xls/table"))?;
        let mut read = |name: &str| need(from_mut(&mut archive), name.as_bytes());
        let mut maps = HashMap::new();
        for row in parse_table(&read("mapname.csv")?) {
            let name = cell(&row, 1).to_owned();
            maps.entry(number(&row, 0)).or_insert(name);
        }
        let mut hair: HashMap<_, Vec<_>> = HashMap::new();
        for row in parse_table(&read("hair_info.csv")?) {
            let option = cell(&row, 3).parse::<i16>().unwrap_or(-1);
            let look = Hair {
                style: number(&row, 2),
                option: u32::from(option as u16),
                group: number(&row, 4),
                names: [5, 6].map(|i| cell(&row, i).to_owned()),
            };
            let all = hair.entry(number(&row, 0)).or_default();
            all.push((number(&row, 1), look));
        }
        let mut rows = parse_table(&read("motion.csv")?);
        // One tab of the emotion window after the other (`0x7a0950`).
        rows.sort_by_key(|r| number(r, 7));
        let mut motions: HashMap<_, Vec<_>> = HashMap::new();
        for row in &rows {
            motions.entry(number(row, 0)).or_default().push(Motion {
                number: number(row, 2) as u16,
                name: cell(row, 3).to_owned(),
                repeats: number(row, 4) != 0,
            });
        }
        Ok(Self {
            strings: parse_strings(&read("strtable.csv")?),
            maps,
            hair,
            motions,
            face_types: parse_table(&read("face_type.csv")?),
            faces: parse_table(&read("face_info.csv")?),
        })
    }

    /// Empty if there is no such text, like `0x553970`.
    pub fn get(&self, key: &str) -> &str {
        self.strings.get(key).map_or("", String::as_str)
    }

    pub fn fields(&self, c: &Character) -> Fields {
        let [first, second, technical, third] = c.job_levels;
        let (level, job) = (c.level, c.job);
        let (levels, other, other_level) = match job % 10 {
            _ if c.race == 3 => (format!("{level} / -"), String::new(), String::new()),
            3 => {
                let other = self.job(job + 2);
                (format!("{level} / {second}"), other, technical.to_string())
            }
            5 => {
                let other = self.job(job - 2);
                (format!("{level} / {technical}"), other, second.to_string())
            }
            7 => (format!("{level} / {third}"), String::new(), String::new()),
            _ if job == 120 => (format!("{level} / {third}"), String::new(), String::new()),
            _ => (format!("{level} / {first}"), String::new(), String::new()),
        };
        let gender = match c.gender {
            0 => "GAME_CHRMAKE_SEX_MALE",
            1 => "GAME_CHRMAKE_SEX_FEMALE",
            _ => "",
        };
        [
            c.name.clone(),
            self.race(c).to_owned(),
            self.get(gender).to_owned(),
            self.job(job),
            self.face(c.face),
            self.hair_color(c.hair_color, c.gender),
            levels,
            other,
            other_level,
            self.map(c.map_id),
            c.quests_left.to_string(),
        ]
    }

    fn race(&self, c: &Character) -> &str {
        self.get(match (c.race, c.rebirth) {
            (0, false) => "GAME_RACE_HUMAN",
            (1, false) => "GAME_RACE_ANGEL",
            (2, false) => "GAME_RACE_DEVIL",
            (0, true) => "GAME_RACE_HIHUMAN",
            (1, true) => "GAME_RACE_ARCANGEL",
            (2, true) => "GAME_RACE_HIDEVIL",
            (3, _) => "GAME_RACE_DEM",
            // The client reads past its table here.
            _ => "",
        })
    }

    pub fn job(&self, id: i32) -> String {
        let job = JOBS.iter().find(|(job, _)| *job == id);
        job.map_or_else(String::new, |(_, name)| {
            self.get(&format!("GAME_JOB_{name}")).to_owned()
        })
    }

    /// The faces that an item can give: number, kind and colour of the eyes.
    pub fn faces_of(&self, item: u32) -> Vec<[u32; 3]> {
        let rows = self.faces.iter().filter(|r| number(r, 0) == item);
        rows.map(|r| [1, 2, 3].map(|i| number(r, i))).collect()
    }

    /// Nothing for an item that teaches none.
    pub fn motions_of(&self, item: u32) -> &[Motion] {
        self.motions.get(&item).map_or(&[], Vec::as_slice)
    }

    pub fn has_hair(&self, item: u32) -> bool {
        self.hair.contains_key(&item)
    }

    pub fn hair_of(&self, item: u32, gender: u32) -> impl Iterator<Item = &Hair> {
        let all = self.hair.get(&item).into_iter().flatten();
        let fits = move |of: u32| of == gender || of == 2;
        all.filter(move |h| fits(h.0)).map(|h| &h.1)
    }

    /// `0x65fe70`.
    pub fn face(&self, face: u32) -> String {
        let listed = self.face_types.iter().find(|r| number(r, 0) == face);
        let face = listed.map_or(face, |row| number(row, 2));
        let built_in = match face {
            0..=4 => Some(face + 1),
            10..=14 => Some(face - 4),
            20..=24 => Some(face - 9),
            100..=104 => Some(face - 84),
            _ => None,
        };
        if let Some(n) = built_in {
            return self.get(&format!("GAME_CHRMAKE_FACE_{n}")).to_owned();
        }
        let Some(kind) = self.faces.iter().find(|r| number(r, 1) == face) else {
            return String::new();
        };
        let kind = number(kind, 2);
        if (105..=199).contains(&kind) {
            let text = self.get("GAME_CHRMAKE_FACE_NEW");
            return text.replace("%d", &kind.to_string());
        }
        let mut named = self.faces.iter();
        let named = named.find(|r| number(r, 2) == kind && number(r, 3) == 0);
        named.map_or_else(String::new, |row| cell(row, 4).to_owned())
    }

    /// `0x87f2e0`.
    pub fn hair_color(&self, color: u32, gender: u32) -> String {
        let suffix = match (color, gender) {
            (70..=72, 0) => "M",
            (70..=72, _) => "F",
            _ => "",
        };
        let key = format!("GAME_CHRMAKE_HAIRCL_{color:02}{suffix}");
        self.get(&key).to_owned()
    }

    /// `0x8a7950`: a map without a name has that of the area's first.
    pub fn map(&self, id: u32) -> String {
        let name = self
            .maps
            .get(&id)
            .or_else(|| self.maps.get(&(id / 1000 * 1000)));
        name.cloned().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_follow_the_client() {
        let t = Texts::open(Path::new("../../data")).unwrap();
        let mut c = Character {
            name: "Aragon".into(),
            job: 3,
            level: 50,
            job_levels: [50, 12, 34, 9],
            hair_color: 7,
            map_id: 10_023_000,
            quests_left: 5,
            ..Default::default()
        };
        let want = [
            "Aragon",
            "Emil",
            "Male",
            "Blademaster",
            "Face 1",
            "Candy Yellow",
            "50 / 12",
            "Bounty Hunter",
            "34",
            "Uptown",
            "5",
        ];
        assert_eq!(t.fields(&c), want);
        c.job = 5;
        assert_eq!(t.fields(&c)[6..9], ["50 / 34", "Blademaster", "12"]);
        c.job = 7;
        assert_eq!(t.fields(&c)[6..9], ["50 / 9", "", ""]);
        c.job = 1;
        assert_eq!(t.fields(&c)[6], "50 / 50");
        (c.race, c.job, c.rebirth) = (3, -100, true);
        assert_eq!(t.fields(&c)[1..4], ["DEM", "Male", "DEM"]);
        assert_eq!(t.fields(&c)[6], "50 / -");
        for (face, name) in [
            (0, "Face 1"),
            (5, ""),
            (10, "Face 6"),
            (1005, "Face 6"),
            (110, "Face 105"),
            (200, "Catty (Momo)"),
        ] {
            assert_eq!(t.face(face), name, "{face}");
        }
        assert_eq!(
            (t.hair_color(70, 1), t.hair_color(13, 0)),
            ("Rose".into(), "".into())
        );
        assert_eq!(t.map(10_001_002), "Cape Northerin");
    }

    #[test]
    fn every_job_has_a_name() {
        let t = Texts::open(Path::new("../../data")).unwrap();
        for (id, name) in JOBS {
            assert!(!t.job(id).is_empty(), "{name}");
        }
    }
}
