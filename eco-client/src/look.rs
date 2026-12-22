//! Which models a character is made of: from the look and the worn items in the login server's packets to names of
//! `attr` entries and animations. Nothing is loaded here.
//!
//! From eco.exe: item list `0x6732b0`, default names `0x8fb250`, merging `0x8fc1d0`, file names `0x8fa750` (body) and
//! `0x8fa8f0` (parts), animation names `0x8fedc0` and `0x8ff680`, and their replacements `0x936150` and `0x936780`.

use crate::net::invalid;
use eco_assets::archive::Archive;
use eco_assets::table::parse_table;
use eco_protocol::login::Character;
use std::array::from_fn;
use std::collections::{HashMap, HashSet};
use std::io::Result;
use std::path::Path;

/// Indexes into [`Parts::body`]: pieces that share the first one's skeleton.
const UPPER: usize = 0;
const LOWER: usize = 1;
const BOOTS: usize = 2;
/// Shorts, thighs and lower legs.
const LEGS: std::ops::Range<usize> = 3..6;
const DEM_ARM: usize = 6;

/// Indexes into [`Parts::slots`].
const FACE: usize = 0;
const HAIR: usize = 1;
const HALO: usize = 2;
const WIG: usize = 4;
const WINGS: usize = 14;
const TAIL: usize = 17;
const ATTACHED_HAIR: usize = 18;
/// Extra waist part; a DEM machine body that has it hovers.
const HOVER: usize = 26;

/// Names without their race or gender prefix, empty where there is nothing.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Parts {
    pub body: [String; 7],
    /// Part N hangs from socket `sNN` of the body.
    pub slots: [String; 27],
    /// Number that replaces the colour of the legs, 0 for none.
    tights: u32,
    /// Plays the hovering animations of the DEM machine body.
    hovers: bool,
}

struct Item {
    pict: u32,
    kind: String,
}

/// What a character does on the select screen.
#[derive(Clone, Copy)]
pub struct Motions {
    pub idle: &'static str,
    pub walk: &'static str,
    /// Chosen to play with. TODO: weapons of kind EXSWORD and EXGUN have their own, add with their action table.
    pub confirm: &'static str,
    /// While the window that asks for the deletion key is open.
    pub delete: &'static str,
    /// The weapon stays in sight in every motion.
    pub keeps_weapon: bool,
}

pub struct Tables {
    items: HashMap<u32, Item>,
    /// What an item looks like, by its pict id.
    picts: HashMap<u32, Parts>,
    /// Face number to the rest of its name.
    face_types: HashMap<u32, String>,
    /// Face number to type and iris colour.
    faces: HashMap<u32, (u32, u32)>,
    /// Hair styles that a hat keeps in the character's own colour.
    hat_hair: HashSet<u32>,
    /// `chronicle_reward.csv`, one map per block: 2 halo, 3 wings and 4 their colour for Titania; 5 tail, 6 wings and
    /// 7 their colour for Dominion.
    rewards: Vec<HashMap<u32, String>>,
    /// Motion to play when one is missing.
    substitutes: HashMap<String, String>,
    /// The same for the DEM machine body: walking, hovering.
    dem_substitutes: HashMap<String, [String; 2]>,
}

pub fn cell(row: &[String], i: usize) -> &str {
    row.get(i).map_or("", String::as_str)
}

/// 0 if it is not a number, like the client's `atoi`.
pub fn number(row: &[String], i: usize) -> u32 {
    cell(row, i).parse().unwrap_or(0)
}

impl Tables {
    pub fn open(data: &Path) -> Result<Self> {
        let mut archive = Archive::open(&data.join("xls/table"))?;
        let mut table = |name: &str| {
            let bytes = archive.read(name)?;
            let bytes = bytes.ok_or_else(|| invalid(format!("{name} tidak ada di arsip")))?;
            Ok::<_, std::io::Error>(parse_table(&bytes))
        };

        let mut items = HashMap::new();
        for name in ["", "2", "3", "4", "5", "6", "7"] {
            for row in table(&format!("item{name}.csv"))? {
                let item = Item {
                    pict: number(&row, 1),
                    kind: cell(&row, 5).to_owned(),
                };
                items.insert(number(&row, 0), item);
            }
        }
        let mut picts = HashMap::new();
        for name in ["itempict", "partner_itempict", "monsterpict", "npcpict"] {
            for row in table(&format!("{name}.csv"))? {
                // The first row with an id counts, unlike for items.
                picts.entry(number(&row, 0)).or_insert_with(|| Parts {
                    body: [2, 3, 4, 36, 37, 38, 39].map(|i| cell(&row, i).to_owned()),
                    slots: from_fn(|i| cell(&row, 5 + i).to_owned()),
                    tights: number(&row, 33),
                    hovers: false,
                });
            }
        }
        let mut rewards = Vec::new();
        for row in table("chronicle_reward.csv")? {
            if cell(&row, 0).contains("CR") {
                rewards.push(HashMap::new());
            } else if let Some(block) = rewards.last_mut() {
                block.insert(number(&row, 0), cell(&row, 2).to_owned());
            }
        }
        let mut faces = HashMap::new();
        for row in table("face_info.csv")? {
            let look = (number(&row, 2), number(&row, 3));
            faces.entry(number(&row, 1)).or_insert(look);
        }
        let text = |row: &[String], i| cell(row, i).to_owned();
        let mut dem_substitutes = HashMap::new();
        for row in table("dem_act_tbl.csv")? {
            // Two motions are in there twice; the first counts (`0x937350`).
            let motions = [text(&row, 1), text(&row, 2)];
            dem_substitutes.entry(text(&row, 0)).or_insert(motions);
        }
        Ok(Self {
            items,
            picts,
            face_types: table("face_type.csv")?
                .iter()
                .map(|r| (number(r, 0), text(r, 1)))
                .collect(),
            faces,
            hat_hair: table("hathair.csv")?.iter().map(|r| number(r, 0)).collect(),
            rewards,
            substitutes: table("sub_act_tbl.csv")?
                .iter()
                .map(|r| (text(r, 0), text(r, 1)))
                .collect(),
            dem_substitutes,
        })
    }

    /// `worn` in the order of packet 0x0029.
    pub fn parts(&self, look: &Character, worn: &[u32]) -> Parts {
        // What an item fills in replaces what an earlier one did, "null" included; the item's type does not matter.
        let mut parts = Parts::default();
        for (i, id) in worn.iter().take(14).enumerate() {
            let pict = self.items.get(id).map_or(0, |item| item.pict);
            let Some(pict) = self.picts.get(&pict).filter(|_| pict > 0) else {
                continue;
            };
            let from = pict.body.iter().chain(&pict.slots);
            for (to, from) in parts.body.iter_mut().chain(&mut parts.slots).zip(from) {
                if !from.is_empty() {
                    to.clone_from(from);
                }
            }
            if pict.tights != 0 {
                parts.tights = pict.tights;
            }
            // Only the lower body's own row counts here, "null" included (`0x8fe470`).
            if i == 6 {
                parts.hovers = look.form == 1 && !pict.slots[HOVER].is_empty();
            }
        }

        let own = self.defaults(look);
        if look.form == 1 {
            if !parts.slots[HOVER].is_empty() {
                for i in [LOWER, BOOTS].into_iter().chain(LEGS) {
                    parts.body[i].clear();
                }
            } else if parts.body[LOWER].is_empty() {
                parts.body[LOWER].clone_from(&own.body[LOWER]);
            }
            // A human head on the machine body.
            if parts.slots[FACE] == "31_50_00" {
                let human = self.defaults(&Character {
                    form: 0,
                    ..look.clone()
                });
                for i in [HAIR, WIG, FACE] {
                    if i != WIG || !human.slots[i].is_empty() {
                        parts.slots[i].clone_from(&human.slots[i]);
                    }
                }
            }
        } else {
            for i in LEGS {
                if parts.body[i].is_empty() {
                    parts.body[i].clone_from(&own.body[i]);
                }
            }
        }
        for i in [UPPER, DEM_ARM] {
            if parts.body[i].is_empty() {
                parts.body[i].clone_from(&own.body[i]);
            }
        }
        for (to, from) in parts.slots.iter_mut().zip(own.slots) {
            if to.is_empty() {
                *to = from;
            }
        }

        let hair = &mut parts.slots[HAIR];
        if !hair.is_empty() && hair != "null" {
            *hair = self.hat_hair(look, hair);
        }
        // A signed byte in the client, which skips negative ones.
        if look.hair_color < 128 {
            recolor(&mut parts.slots[ATTACHED_HAIR], look.hair_color, |name| {
                Some(name.get(3..)?.find('_')? + 3)
            });
        }
        if (1..1000).contains(&parts.tights) {
            for i in LEGS {
                recolor(&mut parts.body[i], parts.tights, |name| name.rfind('_'));
            }
        }
        if look.race != 3 || look.form != 1 {
            parts.body[DEM_ARM].clear();
        }
        for name in parts.body.iter_mut().chain(&mut parts.slots) {
            if name == "null" {
                name.clear();
            }
        }
        parts
    }

    /// The character without equipment, `0x8fb250`.
    fn defaults(&self, look: &Character) -> Parts {
        let mut parts = Parts::default();
        let (body, slots) = (&mut parts.body, &mut parts.slots);
        if look.race == 3 && look.form == 1 {
            let kind = if look.gender == 0 { "03" } else { "06" };
            body[UPPER] = format!("30_{kind}_01");
            body[LOWER] = format!("33_{kind}_01");
            body[DEM_ARM] = format!("32_{kind}_01");
            slots[FACE] = format!("31_{kind}_01");
            return parts;
        }
        body[UPPER] = "00_00_00".into();
        for (i, name) in LEGS.zip(["01_00_00", "24_00_00", "25_00_00"]) {
            body[i] = name.into();
        }
        if look.form != 1 {
            slots[HAIR] = hair(look, look.hair_style);
            if look.wig != 0xFFFF {
                slots[WIG] = format!("04_{:02}_{:02}", look.wig, look.hair_color);
            }
        }
        slots[FACE] = self.face(look);

        let reward = |block: usize, id| {
            let name = self.rewards.get(block).and_then(|b| b.get(&id));
            // Unknown ones name nothing that exists.
            name.map_or("", String::as_str)
        };
        // Halo or tail: its slot, the usual one, and the block of others. Wings: the usual ones and their block, which
        // the block of colours follows.
        let (slot, usual, others, usual_wings, wings) = match look.race {
            1 => (HALO, "05_16_00", 2, "18_03", 3),
            2 => (TAIL, "21_00_00", 5, "18_04", 6),
            _ => return parts,
        };
        slots[slot] = match look.tail {
            0 => usual.into(),
            id => reward(others, id).into(),
        };
        let shape = match look.wing {
            0 => usual_wings,
            id => reward(wings, id),
        };
        let color = match look.wing_color {
            0 => "00",
            id => reward(wings + 1, id),
        };
        slots[WINGS] = format!("{shape}_{color}");
        parts
    }

    fn face(&self, look: &Character) -> String {
        let n = look.face;
        if let Some(name) = self.face_types.get(&n) {
            return format!("02_{name}");
        }
        let dem = look.race == 3;
        match n {
            0..100 => format!("02_{:02}_{n:02}", if dem { 6 } else { look.race }),
            100..105 => format!("02_{:02}_{:02}", if dem { 7 } else { 3 }, n % 100),
            // An unknown one reads uninitialised memory in the client; here it is no face.
            _ => self.faces.get(&n).map_or_else(String::new, |(kind, iris)| {
                format!("02_0{kind:3}_{iris:02}")
            }),
        }
    }

    /// Hair a hat asks for, in the character's own colour (`0x8faa70`).
    fn hat_hair(&self, look: &Character, name: &str) -> String {
        let style = match (name.find('_'), name.rfind('_')) {
            (Some(first), Some(last)) if first < last => name[first + 1..last].parse().unwrap_or(0),
            _ => look.hair_style,
        };
        if !self.hat_hair.contains(&style) {
            return name.to_owned();
        }
        let own = matches!((look.gender, look.hair_style), (0, 7) | (1, 14));
        hair(look, if own { look.hair_style } else { style })
    }

    /// How a character stands and walks on the select screen (`0x6734b0`).
    pub fn select_motions(&self, look: &Character, worn: &[u32], parts: &Parts) -> Motions {
        // Index 8 is the right hand.
        let weapon = worn.get(8).and_then(|id| self.items.get(id));
        let weapon = weapon.map_or("", |item| &item.kind);
        let hovers = look.form == 1 && !parts.slots[HOVER].is_empty();
        let bow = matches!(weapon, "BOW" | "LEFT_HANDBAG");
        Motions {
            idle: match () {
                _ if hovers => "900",
                _ if body_type(look) == 4 && bow => "396",
                _ => "111",
            },
            walk: if hovers { "902" } else { "121" },
            confirm: if hovers { "936" } else { "137" },
            delete: "134",
            // Types 24 to 31 of `0x8f5790`.
            keeps_weapon: matches!(
                weapon,
                "EXSWORD"
                    | "EXGUN"
                    | "PARTS_BLOW"
                    | "PARTS_SLASH"
                    | "PARTS_STAB"
                    | "PARTS_LONGRANGE"
                    | "SETPARTS_BLOW"
                    | "SETPARTS_SLASH"
            ),
        }
    }

    /// Animations for the body, best first.
    pub fn body_clips(&self, look: &Character, parts: &Parts, motion: &str) -> Vec<String> {
        let Some((own, name)) = split_clip(look, &parts.body[UPPER], 2) else {
            return Vec::new();
        };
        if own.is_empty() {
            let motions = std::iter::once(motion).chain(self.substitutes(motion));
            return motions.map(|m| format!("{name}{m}")).collect();
        }
        let machine = look.race == 3 && look.form == 1;
        let shared = if look.gender == 1 && !machine {
            "01"
        } else {
            "00"
        };
        let mut clips = vec![
            format!("{own}{name}{motion}"),
            format!("{shared}{name}{motion}"),
        ];
        let machine = self.machine_motion(look, parts, motion);
        clips.extend(machine.map(|m| format!("{shared}{name}{m}")));
        let others = self.substitutes(motion);
        clips.extend(others.map(|m| format!("{shared}{name}{m}")));
        clips
    }

    /// Animations for the part called `part`, best first. Most parts have none.
    pub fn slot_clips(
        &self,
        look: &Character,
        parts: &Parts,
        part: &str,
        motion: &str,
    ) -> Vec<String> {
        let Some((own, name)) = split_clip(look, part, 3) else {
            return Vec::new();
        };
        if own.is_empty() {
            let motions = std::iter::once(motion).chain(self.substitutes(motion));
            return motions.map(|m| format!("{name}{m}")).collect();
        }
        let shared = if look.gender == 1 { "01" } else { "00" };
        let mut clips = vec![
            format!("{own}{name}{motion}"),
            format!("{shared}{name}{motion}"),
        ];
        if look.race == 3 {
            clips.push(format!("00{name}{motion}"));
        }
        let machine = self.machine_motion(look, parts, motion);
        clips.extend(machine.map(|m| format!("{shared}{name}{m}")));
        let others: Vec<_> = match self.substitutes.contains_key(motion) {
            true => self.substitutes(motion).collect(),
            false => vec!["111"],
        };
        for m in others {
            clips.extend([&own, shared].map(|prefix| format!("{prefix}{name}{m}")));
        }
        if look.gender == 1 {
            clips.push(format!("00{name}111"));
        }
        clips
    }

    /// Motions to try instead, each found through the one before.
    fn substitutes(&self, motion: &str) -> impl Iterator<Item = &str> {
        let next = |m: &str| {
            let to = self.substitutes.get(m)?;
            (!to.is_empty()).then_some(to.as_str())
        };
        // The limit is for a table that goes round in circles.
        std::iter::successors(next(motion), move |m| next(m)).take(16)
    }

    fn machine_motion(&self, look: &Character, parts: &Parts, motion: &str) -> Option<&str> {
        let machine = look.race == 3 && look.form == 1;
        let motions = self.dem_substitutes.get(motion).filter(|_| machine)?;
        Some(&motions[usize::from(parts.hovers)])
    }
}

/// 0 and 1 Emil, 2 and 3 Titania, 4 and 5 Dominion, 6 and 7 DEM; the odd ones are female.
fn body_type(look: &Character) -> u32 {
    look.race * 2 + look.gender
}

fn hair(look: &Character, style: u32) -> String {
    let color = match (look.gender, look.hair_style) {
        (0, 7) => 50,
        _ => look.hair_color,
    };
    format!("03_{style:02}_{color:02}")
}

/// Writes `color` over the two characters after the `_` that `find` points at.
fn recolor(name: &mut String, color: u32, find: impl Fn(&str) -> Option<usize>) {
    if name.is_empty() || name == "null" {
        return;
    }
    if let Some(at) = find(name) {
        let end = name.len().min(at + 3);
        if name.is_char_boundary(end) {
            name.replace_range(at + 1..end, &format!("{color:02}"));
        }
    }
}

/// Whether a name still needs a prefix. None if it is not a part name at all.
fn unprefixed(name: &str) -> Option<bool> {
    name.find('_').map(|at| at < 3)
}

/// `attr` entries to try for a body piece.
pub fn body_files(look: &Character, name: &str) -> Vec<String> {
    let shared = if look.gender == 1 && look.form != 1 {
        "01"
    } else {
        "00"
    };
    match unprefixed(name) {
        Some(true) => vec![
            format!("0{}_{name}.TXT", body_type(look)),
            format!("{shared}_{name}.TXT"),
        ],
        Some(false) => vec![format!("{name}.TXT")],
        None => Vec::new(),
    }
}

/// `attr` entries to try for a part. The race makes no difference.
pub fn slot_files(look: &Character, name: &str) -> Vec<String> {
    match unprefixed(name) {
        Some(false) => vec![format!("{name}.TXT")],
        _ if name.is_empty() => Vec::new(),
        _ if look.gender == 1 => vec![format!("01_{name}.TXT"), format!("00_{name}.TXT")],
        _ => vec![format!("00_{name}.TXT")],
    }
}

/// Prefix and middle of a clip name, `05` and `_00_`. Names that carry their own prefix give an empty one, and keep
/// `fields` numbers in the middle.
fn split_clip(look: &Character, name: &str, fields: usize) -> Option<(String, String)> {
    let head = |n: usize| {
        let end = name.match_indices('_').nth(n - 1).map(|(i, _)| i + 1);
        end.map_or_else(|| format!("{name}_"), |end| name[..end].to_owned())
    };
    Some(match unprefixed(name)? {
        // Without the prefix there is one number less.
        true => (
            format!("{:02}", body_type(look)),
            format!("_{}", head(fields - 1)),
        ),
        false => (String::new(), head(fields)),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Two real characters' equipment, with an example face and hair.
    pub const DOMINION: [u32; 14] = [
        50045700, 50045700, 0, 0, 0, 50001200, 50210300, 0, 60044200, 60032300, 50066300, 0, 0, 0,
    ];
    pub const EMIL: [u32; 14] = [
        50128500, 50128500, 0, 50128600, 50096700, 60152100, 50234900, 50082600, 60028000,
        60032300, 50234900, 0, 10156500, 0,
    ];

    pub fn look(race: u32, gender: u32) -> Character {
        Character {
            race,
            gender,
            hair_color: 50,
            wig: 0xFFFF,
            ..Default::default()
        }
    }

    fn tables() -> Tables {
        Tables::open(Path::new("../../data")).unwrap()
    }

    fn slots(parts: &Parts) -> Vec<(usize, &str)> {
        let slots = parts.slots.iter().map(String::as_str).enumerate();
        slots.filter(|(_, name)| !name.is_empty()).collect()
    }

    #[test]
    fn dressed_characters() {
        let t = tables();
        let dominion = look(2, 1);
        let parts = t.parts(&dominion, &DOMINION);
        let body = [
            "00_03_57", "26_02_57", "09_13_53", "", "24_01_00", "25_01_00", "",
        ];
        assert_eq!(parts.body, body);
        let want = [
            (0, "02_02_00"),
            (1, "03_00_50"),
            (3, "06_14_50"),
            (12, "12_14_51"),
            (13, "11_11_52"),
            (14, "18_04_00"),
            (17, "21_00_00"),
        ];
        assert_eq!(slots(&parts), want);
        let motions = t.select_motions(&dominion, &DOMINION, &parts);
        assert_eq!((motions.idle, motions.walk), ("111", "121"));

        let parts = t.parts(&look(0, 1), &EMIL);
        assert_eq!(parts.body, ["00_1464_00", "23_121_00", "", "", "", "", ""]);
        let want = [
            (0, "02_00_00"),
            (1, "03_00_50"),
            (3, "06_267_00"),
            (7, "07_111_00"),
            (11, "08_138_00"),
            (12, "10_94_00"),
            (13, "11_11_52"),
            (25, "18_104_00"),
        ];
        assert_eq!(slots(&parts), want);
    }

    #[test]
    fn hats_tights_and_looks() {
        let t = tables();
        let mut c = Character {
            hair_style: 5,
            wig: 0,
            ..look(2, 1)
        };
        // This hat brings its own hair and hides the wig.
        let hat = [50023380];
        let parts = t.parts(&c, &hat);
        assert_eq!(
            (&*parts.slots[1], &*parts.slots[2]),
            ("03_10_50", "05_25_50")
        );
        assert!(parts.slots[4].is_empty());
        c = Character {
            hair_style: 7,
            hair_color: 3,
            ..look(0, 0)
        };
        assert_eq!(t.parts(&c, &hat).slots[1], "03_07_50");

        let parts = t.parts(&look(1, 1), &[50011111]);
        assert_eq!(parts.body[3..6], ["01_00_03", "24_00_03", "25_00_03"]);
        assert_eq!(
            (&*parts.slots[2], &*parts.slots[14]),
            ("05_16_00", "18_03_00")
        );

        c = Character {
            face: 2864,
            tail: 61,
            wing: 65,
            wing_color: 75,
            ..look(2, 1)
        };
        let parts = t.parts(&c, &[]);
        let got = [0, 14, 17].map(|i| parts.slots[i].as_str());
        assert_eq!(got, ["02_0326_13", "18_61_01", "21_00_02"]);

        // Its row is in another table, and its name already has a prefix.
        let demon = t.parts(&look(0, 0), &[10017700]);
        assert_eq!(
            slot_files(&look(0, 0), &demon.slots[14]),
            ["2036_00_00_00.TXT"]
        );
    }

    #[test]
    fn machine_body() {
        let t = tables();
        let dem = Character {
            form: 1,
            ..look(3, 1)
        };
        let parts = t.parts(&dem, &[]);
        assert_eq!(
            parts.body,
            ["30_06_01", "33_06_01", "", "", "", "", "32_06_01"]
        );
        assert_eq!(slots(&parts), [(0, "31_06_01")]);
        assert_eq!(body_files(&dem, &parts.body[0])[1], "00_30_06_01.TXT");
        assert_eq!(t.body_clips(&dem, &parts, "111")[1], "00_30_111");
        assert_eq!(t.body_clips(&dem, &parts, "210")[2], "00_30_111");
        // An axe for a hand, which only the machine body has room for.
        let axe = [0, 0, 0, 0, 0, 0, 0, 0, 81400000];
        assert_eq!(t.parts(&dem, &axe).body[6], "32_03_00");
        assert_eq!(t.parts(&look(3, 0), &axe).body[6], "");
    }

    #[test]
    fn clip_names() {
        let t = tables();
        let c = look(2, 1);
        let parts = t.parts(&c, &DOMINION);
        assert_eq!(t.body_clips(&c, &parts, "111"), ["05_00_111", "01_00_111"]);
        let wings = t.slot_clips(&c, &parts, "18_04_00", "111");
        assert_eq!(wings, ["05_18_04_111", "01_18_04_111", "00_18_04_111"]);
        let bow = t.slot_clips(&look(2, 0), &parts, "02_02_00", "396");
        assert_eq!(bow[..2], ["04_02_02_396", "00_02_02_396"]);
        assert!(bow.contains(&"00_02_02_111".to_owned()));
        let own = Parts {
            body: from_fn(|_| "8180_00_00_00".into()),
            ..parts
        };
        assert_eq!(t.body_clips(&c, &own, "111"), ["8180_00_111"]);
    }
}
