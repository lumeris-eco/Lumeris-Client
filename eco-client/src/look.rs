//! Which models a character is made of: from the look and the worn items in the login server's packets to names of
//! `attr` entries and animations. Nothing is loaded here.
//!
//! From eco.exe: item list `0x6732b0`, default names `0x8fb250`, merging `0x8fc1d0`, file names `0x8fa750` (body) and
//! `0x8fa8f0` (parts), animation names `0x8fedc0` and `0x8ff680`, and their replacements `0x936150` and `0x936780`.
//! For maps: motions by weapon `0x903425` and `0x8e4350`, NPCs `0x963fc0`, monsters `0x960470`, partners `0x5576b0`.

use crate::demic::Chips;
use crate::dual_ui::Jobs;
use crate::item_more::More;
use crate::journey::Lore;
use crate::net::invalid;
use crate::quests::Book;
use crate::status_ui::Plan;
use crate::words::Words;
use crate::world_map::Atlas;
use eco_assets::archive::Archive;
use eco_assets::table::parse_table;
use eco_protocol::login::Character;
use eco_protocol::map::Outfit;
use std::array::from_fn;
use std::collections::{HashMap, HashSet};
use std::io::Result;
use std::path::Path;
use std::sync::LazyLock;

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

/// What a machine body that hovers does instead of a motion (`0x8fadf0`).
const HOVERING: [(u16, u16); 44] = [
    (111, 900),
    (113, 935),
    (121, 902),
    (122, 903),
    (135, 933),
    (137, 936),
    (142, 934),
    (331, 901),
    (332, 904),
    (333, 907),
    (341, 916),
    (344, 918),
    (346, 921),
    (348, 919),
    (350, 920),
    (354, 910),
    (361, 940),
    (362, 941),
    (363, 941),
    (364, 942),
    (367, 909),
    (369, 937),
    (370, 939),
    (383, 938),
    (389, 925),
    (419, 922),
    (426, 923),
    (427, 924),
    (452, 917),
    (484, 926),
    (485, 929),
    (486, 930),
    (487, 931),
    (488, 932),
    (489, 905),
    (490, 906),
    (491, 908),
    (492, 911),
    (493, 912),
    (494, 913),
    (495, 914),
    (496, 915),
    (497, 927),
    (498, 928),
];
/// The motions of one that has nothing in its right hand.
const HOVERING_SET: u32 = 98;

/// Names without their race or gender prefix, empty where there is nothing.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Parts {
    pub body: [String; 7],
    /// Part N hangs from socket `sNN` of the body.
    pub slots: [String; 27],
    /// Number that replaces the colour of the legs, 0 for none.
    tights: u32,
    /// Effect of a blow with it, 0 for none.
    spark: u32,
    /// Plays the hovering animations of the DEM machine body.
    hovers: bool,
}

/// A row of the item tables.
pub struct Item {
    pub pict: u32,
    kind: String,
    /// Its type as a number: the place in [`ITEM_TYPES`].
    pub class: u8,
    pub icon: u32,
    pub name: String,
    pub two_handed: bool,
    /// Who it is used on.
    pub target: String,
    /// How far away that can be, in cells.
    pub range: i32,
    /// Male and female.
    pub genders: [bool; 2],
    /// Only lent, for some time.
    pub rented: bool,
    /// A small picture over its own: for real money and rented, for real money, or cannot be exchanged (`0x8cac90`).
    pub mark: Option<u32>,
    /// What it is good for, with its lines.
    pub about: String,
    /// The points of the player for giving it back, 0 if nothing says how many, nothing if it is not taken.
    pub recycled: Option<i32>,
    /// Columns 6 to 101 of its row, for [`Item::column`].
    numbers: Box<[i32]>,
    /// Columns 102 to 151: a bit for each job that can wear it.
    jobs: u64,
    /// Bought with real money.
    pub cash: bool,
    /// Never goes to anyone else (`0x951b10`).
    pub locked: bool,
    /// The partner or pet that it is.
    pub pet: u32,
    /// Motions of whoever has it, on foot and as a machine.
    pub sets: [u32; 2],
    /// The motions of whoever possesses its rider, by place, 0 for their own.
    pub seat_sets: [u32; 4],
    /// A bit for each army and for each joint job that can wear it.
    pub armies: u8,
    pub joint: u8,
}

/// Columns of the item tables.
pub const PRICE: usize = 6;
pub const WEIGHT: usize = 7;
pub const VOLUME: usize = 8;
pub const WORN_VOLUME: usize = 9;
pub const REPAIR: usize = 11;
/// Belongs to an event.
pub const EVENT: usize = 14;
pub const DYE: usize = 16;
pub const STACKABLE: usize = 17;
pub const USABLE: usize = 19;
/// Of the hair that it dyes.
pub const COLOR: usize = 20;
/// The first of the races and requirements, in the order of the tables.
pub const RACES: usize = 86;
pub const LEVEL: usize = 92;
pub const REBIRTH: usize = 93;
pub const NEEDS: usize = 94;

impl Item {
    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// A number of its row, 0 for columns that are not kept.
    pub fn column(&self, n: usize) -> i32 {
        let kept = n.checked_sub(PRICE).and_then(|n| self.numbers.get(n));
        kept.copied().unwrap_or(0)
    }

    /// Whether this job can wear it. The third jobs were added behind the others.
    pub fn fits_job(&self, job: u32) -> bool {
        let bit = match (job, job % 10) {
            (0, _) => 0,
            (120, _) => 49,
            (_, 1) => 1 + job / 10 * 3,
            (_, 3) => 2 + job / 10 * 3,
            (_, 5) => 3 + job / 10 * 3,
            (_, 7) => 37 + job / 10,
            _ => return false,
        };
        self.jobs >> bit.min(63) & 1 != 0
    }

    /// 1 Emil, 2 Titania, 4 Dominion, 8 DEM.
    pub fn races(&self) -> u32 {
        let fits = |i: usize| u32::from(self.column(RACES + i) != 0) << i;
        (0..4).map(fits).sum()
    }
}

/// `0xcddb58`
#[rustfmt::skip]
const ITEM_TYPES: [&str; 131] = [
    "NONE", "POTION", "FOOD", "MARIONETTE", "CSWAR_MARIO", "TREASURE_BOX", "CONTAINER", "TIMBER_BOX", "SEED", "FG_SEED", "IRIS_CARD",
    "SKETCHBOOK", "DEMIC_CHIP", "GOLEM", "SCROLL", "SKILLBOOK", "MONEY", "CATALOG", "STAMP", "ITDGN_CREATE", "FURNITURE", "FREESCROLL",
    "USE", "FACECHANGE", "EXEMOTION", "FG_GARDEN_FLOOR", "FG_STUMP_BASE", "FG_STUMP_SAIL", "FG_GARDEN_MODELHOUSE",
    "FG_GARDEN_CUSTOMHOUSE", "FG_HOUSE_ROOF", "FG_HOUSE_WALL", "FG_ROOM_FLOOR", "FG_ROOM_WALL", "FG_FLYING_SAIL", "FF_BODY",
    "FF_FLOOR", "FF_CASTLE", "FF_ROOM_FLOOR", "FF_ROOM_WALL", "FF_BOOTH", "FF_ATTRACTION_UNIT", "PETFOOD", "BAIT_ANIMAL",
    "BAIT_INSECT", "BAIT_BIRD", "BAIT_WATER_ANIMAL", "ROBOT_GROW_ATKHIT", "ROBOT_GROW_MAGSKLHIT", "ROBOT_GROW_ATKDAM",
    "ROBOT_GROW_MAGSKLDAM", "ROBOT_GROW_CRIHIT", "ROBOT_GROW_MEAL", "ANOTHER_PIECE", "HELM", "ACCESORY_HEAD", "ACCESORY_FACE",
    "ACCESORY_NECK", "ACCESORY_FINGER", "ARMOR_UPPER", "ARMOR_LOWER", "BACKPACK", "COAT", "SHOES", "SHIELD", "ARROW", "BULLET", "SOCKS",
    "OVERALLS", "SLACKS", "BOOTS", "LONGBOOTS", "FULLFACE", "ACCESORY_FACE1", "ACCESORY_FACE2", "ONEPIECE", "BODYSUIT", "HALFBOOTS",
    "FACEBODYSUIT", "COSTUME", "EQ_ALLSLOT", "JOINT_SYMBOL", "EFFECT", "BACK_DEMON", "PET", "PARTNER", "RIDE_PET", "RIDE_PET_ROBOT",
    "RIDE_PARTNER", "UNION_WEAPON", "UNION_COSTUME", "UNION_ACTCUBE", "UNION_FOOD", "SHORT_SWORD", "SWORD", "RAPIER", "CLAW", "KNUCKLE",
    "HAMMER", "AXE", "SPEAR", "STAFF", "BOW", "GUN", "DUALGUN", "RIFLE", "HANDBAG", "LEFT_HANDBAG", "BOOK", "ROPE", "CARD", "THROW",
    "WEDDING", "STRINGS", "DRUM", "ETC_WEAPON", "EXSWORD", "EXGUN", "PARTS_BLOW", "PARTS_SLASH", "PARTS_STAB", "PARTS_LONGRANGE",
    "SETPARTS_BLOW", "SETPARTS_SLASH", "SETPARTS_STAB", "SETPARTS_LONGRANGE", "PARTS_HEAD", "PARTS_BODY", "PARTS_LEG", "PARTS_BACK",
    "PEACE_WEAPON",
];

/// What a character does on the select screen.
#[derive(Clone, Copy)]
pub struct Motions {
    pub idle: &'static str,
    pub walk: &'static str,
    /// Chosen to play with. TODO: weapons of kind EXSWORD and EXGUN have their own, add with their action table.
    pub confirm: &'static str,
    /// While the window that asks for the deletion key is open.
    pub delete: &'static str,
    /// Kind of weapon, for [`Tables::hidden`]. TODO: only whether it is one of those that always stay in sight.
    pub weapon: u32,
}

/// Someone who stands in a map without the server saying so.
#[derive(Clone)]
pub struct Npc {
    pub id: u32,
    pub name: String,
    /// A second line under the name.
    pub title: String,
    pub map: u32,
    pub cell: (i32, i32),
    /// Steps of 45 degrees; from 8 on they start in between.
    pub direction: u32,
    pub scale: f32,
    /// Has no name to see, and cannot be clicked.
    pub nameless: bool,
    pub pict: u32,
    pub motion: u16,
    /// How solid it gets.
    pub alpha: f32,
    /// There from the start.
    pub shown: bool,
    pub shadow: bool,
}

pub struct Monster {
    pub name: String,
    pub pict: u32,
    pub scale: f32,
    /// Row of [`Tables::act`].
    pub set: u32,
    pub level: u32,
    /// Its type, with marks like `_NODIR` in it.
    pub kind: String,
    /// What heals others hurts it (`0x5387d0`).
    pub undead: bool,
    /// Of the name, for special ones (`0x8e4770`).
    pub color: Option<u32>,
}

const ALL_HANDS: [&str; 4] = ["s12", "s13", "s22", "s24"];

/// What someone does, as a column of [`Tables::act`].
pub const STAND: usize = 1;
pub const WALK: usize = 6;
/// The client runs with the motion of this one, not with 7.
pub const RUN: usize = 9;
pub const REST: usize = 0x22;

/// Motions as they are written in file names.
pub fn motion(number: u16) -> &'static str {
    static NAMES: LazyLock<Vec<String>> =
        LazyLock::new(|| (0..10_000).map(|n| format!("{n:03}")).collect());
    NAMES.get(usize::from(number)).map_or("", String::as_str)
}

pub struct Tables {
    pub npcs: Vec<Npc>,
    /// How points are spent by themselves.
    pub plan: Plan,
    pub monsters: HashMap<u32, Monster>,
    /// Files of the small pictures for the box at the bottom (`npc_face_pict.csv`).
    pub speakers: HashMap<u32, String>,
    /// `npcgrp.csv`: file of the large picture, where it stands (left, middle, right) and how far down.
    pub portraits: HashMap<u32, (String, u32, i32)>,
    /// Motions by set and by what is done.
    acts: HashMap<u32, Vec<u16>>,
    /// Those that have several, for blows in a row.
    rows: HashMap<(u32, usize), Vec<u16>>,
    /// `weapon_visible.csv`: by motion, for each kind of weapon.
    visible: HashMap<u16, Vec<u32>>,
    /// Look of a partner to its set.
    partner_sets: HashMap<u32, u32>,
    pub items: HashMap<u32, Item>,
    /// What an item looks like, by its pict id.
    picts: HashMap<u32, Parts>,
    /// By the same: the effect that goes on while it is worn, and the one for each blow.
    pub glows: HashMap<u32, [u32; 2]>,
    /// `stamp.csv`: icon and item, by page and place.
    pub stamps: HashMap<(u32, u32), [u32; 2]>,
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
    /// Looks and sizes of the partners.
    pub partners: Vec<(u32, f32)>,
    /// The same for the DEM machine body: walking, hovering.
    dem_substitutes: HashMap<String, [String; 2]>,
    pub words: Words,
    pub quests: Book,
    pub atlas: Atlas,
    pub pets: crate::partners::Book,
    pub lore: Lore,
    pub more: More,
    pub making: crate::making::Making,
    pub dual: Jobs,
    pub demic: Chips,
    pub depths: crate::depths::Book,
}

pub fn cell(row: &[String], i: usize) -> &str {
    row.get(i).map_or("", String::as_str)
}

/// 0 if it is not a number, like the client's `atoi`.
pub fn number(row: &[String], i: usize) -> u32 {
    cell(row, i).parse().unwrap_or(0)
}

impl Parts {
    fn hovering(&self, motion: &str) -> Option<&'static str> {
        let number = motion.parse::<u16>().ok().filter(|_| self.hovers)?;
        let (_, to) = HOVERING.iter().find(|(from, _)| *from == number)?;
        Some(self::motion(*to))
    }
}

impl Tables {
    pub fn open(data: &Path) -> Result<Self> {
        let mut archive = Archive::open(&data.join("xls/table"))?;
        let mut table = |name: &str| {
            let bytes = archive.read(name)?;
            let bytes = bytes.ok_or_else(|| invalid(format!("{name} tidak ada di arsip")))?;
            Ok::<_, std::io::Error>(parse_table(&bytes))
        };

        let plan = Plan::new(
            &table("status_assign.csv")?,
            &table("status_assign_pri.csv")?,
        );
        let ids = |rows: Vec<Vec<String>>| rows.iter().map(|r| number(r, 0)).collect();
        let locked: HashSet<u32> = ids(table("item_setlockflag.csv")?);
        let rented: HashSet<u32> = ids(table("item_rental.csv")?);
        // `0x954fc0`
        let points: HashMap<u32, (i32, bool)> = table("item_recycle.csv")?
            .iter()
            .map(|r| (number(r, 0), (number(r, 1) as i32, number(r, 2) != 0)))
            .collect();
        let mut items = HashMap::new();
        for name in ["", "2", "3", "4", "5", "6", "7"] {
            for row in table(&format!("item{name}.csv"))? {
                let item = Item {
                    pict: number(&row, 1),
                    kind: cell(&row, 5).to_owned(),
                    class: ITEM_TYPES
                        .iter()
                        .position(|&t| t == cell(&row, 5))
                        .unwrap_or(0) as u8,
                    icon: number(&row, 2),
                    name: cell(&row, 3).to_owned(),
                    two_handed: number(&row, 18) != 0,
                    target: cell(&row, 32).to_owned(),
                    range: number(&row, 34) as i32,
                    genders: [90, 91].map(|i| number(&row, i) != 0),
                    rented: rented.contains(&number(&row, 0)),
                    mark: match number(&row, 0) {
                        id if number(&row, 177) != 0 && rented.contains(&id) => Some(10_000_008),
                        _ if number(&row, 177) != 0 => Some(10_000_004),
                        id if locked.contains(&id) || number(&row, 14) & 0x40 != 0 => {
                            Some(10_000_007)
                        }
                        _ => None,
                    },
                    about: cell(&row, 175).replace("$R", "\n").replace("$r", "\n"),
                    recycled: match points.get(&number(&row, 0)) {
                        _ if number(&row, 179) as i32 <= 0 || number(&row, 14) & 1 != 0 => None,
                        Some(&(points, taken)) => taken.then_some(points),
                        None => Some(0),
                    },
                    numbers: (PRICE..102)
                        .map(|i| cell(&row, i).parse().unwrap_or(0))
                        .collect(),
                    jobs: (0..50)
                        .map(|i| u64::from(number(&row, 102 + i) != 0) << i)
                        .sum(),
                    cash: number(&row, 177) != 0,
                    locked: locked.contains(&number(&row, 0)),
                    pet: number(&row, 168),
                    sets: [169, 170].map(|i| number(&row, i)),
                    seat_sets: [171, 172, 173, 174].map(|i| number(&row, i)),
                    armies: (0..4)
                        .map(|i| u8::from(number(&row, 152 + i) != 0) << i)
                        .sum(),
                    joint: (0..2)
                        .map(|i| u8::from(number(&row, 160 + i) != 0) << i)
                        .sum(),
                };
                items.insert(number(&row, 0), item);
            }
        }
        let mut picts = HashMap::new();
        let mut glows = HashMap::new();
        for name in [
            "itempict",
            "partner_itempict",
            "monsterpict",
            "npcpict",
            "marionettepict",
            "furniturepict",
        ] {
            for row in table(&format!("{name}.csv"))? {
                // The first row with an id counts, unlike for items.
                let own = [32, 35].map(|i| number(&row, i));
                if own != [0; 2] && !picts.contains_key(&number(&row, 0)) {
                    glows.insert(number(&row, 0), own);
                }
                picts.entry(number(&row, 0)).or_insert_with(|| Parts {
                    body: [2, 3, 4, 36, 37, 38, 39].map(|i| cell(&row, i).to_owned()),
                    slots: from_fn(|i| cell(&row, 5 + i).to_owned()),
                    tights: number(&row, 33),
                    spark: number(&row, 34),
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
        let real = |row: &[String], i| cell(row, i).parse().unwrap_or(0.0);
        let mut npcs = Vec::new();
        for name in ["npc.csv", "npc2.csv"] {
            npcs.extend(table(name)?.iter().map(|r| Npc {
                id: number(r, 0),
                name: cell(r, 1).to_owned(),
                title: cell(r, 16).to_owned(),
                map: number(r, 2),
                cell: (number(r, 3) as i32, number(r, 4) as i32),
                direction: number(r, 5),
                scale: real(r, 6),
                nameless: number(r, 8) == 1,
                pict: number(r, 9),
                motion: number(r, 10) as u16,
                alpha: 1.0 - number(r, 11) as f32 / 255.0,
                shown: number(r, 12) == 1,
                shadow: number(r, 13) == 0,
            }));
        }
        npcs.retain(|n| n.id > 0);
        let speakers = table("npc_face_pict.csv")?;
        let speakers = speakers
            .iter()
            .map(|r| (number(r, 0), cell(r, 1).to_owned()));
        let speakers = speakers.collect();
        let mut portraits = HashMap::new();
        for r in table("npcgrp.csv")? {
            let down = cell(&r, 4).parse().unwrap_or(0);
            let portrait = (cell(&r, 1).to_owned(), number(&r, 3), down);
            portraits.entry(number(&r, 0)).or_insert(portrait);
        }
        let monsters = table("monster.csv")?;
        let monsters = monsters.iter().map(|r| {
            let monster = Monster {
                name: cell(r, 1).to_owned(),
                pict: number(r, 2),
                scale: real(r, 6),
                set: number(r, 9),
                level: number(r, 10),
                kind: cell(r, 3).to_owned(),
                undead: number(r, 8) != 0,
                color: [
                    ("_FAKE", 0xFF6E_C7FF),
                    ("_CHRONICLE", 0xFFA7_57A8),
                    ("_PLAYER", 0xFFE6_00E6),
                ]
                .into_iter()
                .find(|(flag, _)| cell(r, 3).contains(flag))
                .map(|(_, color)| color),
            };
            (number(r, 0), monster)
        });
        let acts = table("chr_act_tbl.csv")?;
        let mut rows = HashMap::new();
        for r in &acts {
            for (i, cell) in r.iter().enumerate().filter(|(_, c)| c.contains('|')) {
                let all = cell.split('|').filter_map(|m| m.trim().parse().ok());
                rows.insert((number(r, 0), i), all.collect());
            }
        }
        let acts = acts.iter().map(|r| {
            let first = |cell: &String| cell.split('|').next()?.trim().parse().ok();
            let motions = r.iter().map(|cell| first(cell).unwrap_or(0)).collect();
            (number(r, 0), motions)
        });
        let visible = table("weapon_visible.csv")?;
        let visible = visible.iter().map(|r| {
            let modes = (0..r.len()).map(|i| number(r, i)).collect();
            (number(r, 0) as u16, modes)
        });
        let visible = visible.collect();
        let partners = table("partner_info.csv")?;
        let partner_sets = partners.iter().map(|r| (number(r, 0), number(r, 4)));
        let partner_sets = partner_sets.collect();
        let partners = partners.iter().map(|r| (number(r, 2), real(r, 3)));
        let text = |row: &[String], i| cell(row, i).to_owned();
        let mut dem_substitutes = HashMap::new();
        for row in table("dem_act_tbl.csv")? {
            // Two motions are in there twice; the first counts (`0x937350`).
            let motions = [text(&row, 1), text(&row, 2)];
            dem_substitutes.entry(text(&row, 0)).or_insert(motions);
        }
        Ok(Self {
            speakers,
            portraits,
            plan,
            npcs,
            monsters: monsters.collect(),
            acts: acts.collect(),
            rows,
            visible,
            partner_sets,
            items,
            picts,
            glows,
            stamps: table("stamp.csv")?
                .iter()
                .map(|r| ((number(r, 0), number(r, 1)), [2, 3].map(|i| number(r, i))))
                .collect(),
            partners: partners.collect(),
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
            words: Words::open(data)?,
            quests: Book::open(data)?,
            atlas: Atlas::open(data)?,
            pets: crate::partners::Book::open(data)?,
            lore: Lore::open(data)?,
            more: More::open(&mut table)?,
            making: crate::making::Making::open(&mut table)?,
            dual: Jobs::open(&mut table)?,
            demic: Chips::open(&mut table)?,
            depths: crate::depths::Book::open(data)?,
        })
    }

    /// The effects that what somebody wears gives to a blow.
    pub fn sparks(&self, outfit: &Outfit) -> Vec<u32> {
        let worn = outfit.pictures.iter().take(14);
        let sparks = worn.filter_map(|id| Some(self.picts.get(id)?.spark));
        sparks.filter(|&id| id > 0).collect()
    }

    /// What a partner, a monster or an NPC is made of. Names may have the prefix of a player character, see [`borrowed`].
    pub fn creature(&self, pict: u32) -> Option<Parts> {
        let mut parts = self.picts.get(&pict)?.clone();
        for name in parts.body.iter_mut().chain(&mut parts.slots) {
            if name == "null" {
                name.clear();
            }
        }
        unprefixed(&parts.body[UPPER]).is_some().then_some(parts)
    }

    /// The motion for what is done by someone with this set.
    pub fn act(&self, set: u32, what: usize) -> &'static str {
        let row = self.acts.get(&set).or_else(|| self.acts.get(&0));
        motion(row.and_then(|r| r.get(what)).copied().unwrap_or(0))
    }

    /// All of them.
    pub fn acts(&self, set: u32, what: usize) -> Vec<&'static str> {
        match self.rows.get(&(set, what)) {
            Some(all) => all.iter().map(|&m| motion(m)).collect(),
            None => vec![self.act(set, what)],
        }
    }

    /// The motion for one of several blows in a row.
    pub fn act_nth(&self, set: u32, what: usize, nth: usize) -> &'static str {
        let all = self.acts(set, what);
        let one = all.get(nth % all.len().max(1));
        one.copied().unwrap_or_default()
    }

    /// The set of a player character with these weapons (`0x903425`).
    pub fn set(&self, look: &Character, outfit: &Outfit) -> u32 {
        if self.ridden(look, outfit).is_some() {
            return outfit.mount.set;
        }
        let picture = |i: usize| outfit.pictures.get(i).copied().unwrap_or(0);
        let legs = self.picts.get(&picture(6)).filter(|_| picture(6) > 0);
        let hovers = look.form == 1 && legs.is_some_and(|p| !p.slots[HOVER].is_empty());
        if hovers && picture(8) == 0 {
            return HOVERING_SET;
        }
        let hand = weapon_hand(outfit);
        hand.get(usize::from(hovers)).copied().unwrap_or(0)
    }

    /// [`Self::hidden`] for some motions.
    pub fn hands(
        &self,
        motions: &[&'static str],
        kind: u32,
    ) -> Vec<(&'static str, &'static [&'static str])> {
        let each = motions.iter().map(|m| (*m, self.hidden(m, kind)));
        each.collect()
    }

    /// The hands that are empty in a motion, for a kind of weapon (`0x8f5790`, `0x905590`).
    pub fn hidden(&self, motion: &str, kind: u32) -> &'static [&'static str] {
        let number: u16 = motion.parse().unwrap_or(0);
        let row = self.visible.get(&number);
        // No weapon counts as the first kind here (`0x9628d0`).
        let mode = match row.and_then(|r| r.get(kind.max(1) as usize)) {
            Some(&mode) => mode,
            None => weapon_mode(number, kind),
        };
        match mode {
            1 => &ALL_HANDS[1..],
            2 => &ALL_HANDS[..3],
            3 => &ALL_HANDS,
            4 => &ALL_HANDS[..1],
            5 => &["s12", "s24"],
            _ => &[],
        }
    }

    /// The set of a partner that looks like this (`0x8e8737`).
    pub fn partner_set(&self, pict: u32) -> u32 {
        let fallback = || {
            let same = self.monsters.iter().filter(|(_, m)| m.pict == pict);
            same.min_by_key(|(id, _)| **id).map(|(_, m)| m.set)
        };
        let set = self.partner_sets.get(&pict).copied();
        set.or_else(fallback).unwrap_or(0)
    }

    /// `worn` are item ids in the order of packet 0x0029.
    pub fn parts(&self, look: &Character, worn: &[u32]) -> Parts {
        let pict = |id| self.items.get(id).map_or(0, |item| item.pict);
        self.wear(look, &worn.iter().map(pict).collect::<Vec<_>>())
    }

    /// The same for what the items look like, which is what the map server sends.
    pub fn wear(&self, look: &Character, worn: &[u32]) -> Parts {
        // What an item fills in replaces what an earlier one did, "null" included; the item's type does not matter.
        let mut parts = Parts::default();
        for (i, id) in worn.iter().take(14).enumerate() {
            let Some(pict) = self.picts.get(id).filter(|_| *id > 0) else {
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
            weapon: match matches!(
                weapon,
                "EXSWORD"
                    | "EXGUN"
                    | "PARTS_BLOW"
                    | "PARTS_SLASH"
                    | "PARTS_STAB"
                    | "PARTS_LONGRANGE"
                    | "SETPARTS_BLOW"
                    | "SETPARTS_SLASH"
            ) {
                true => 24,
                false => 0,
            },
        }
    }

    /// [`body_type`] for the names of clips: that of another race if the character stands and moves like one, but not as a machine.
    fn manner(&self, look: &Character) -> u32 {
        let other = self.words.waiting(look.wait).filter(|_| look.form != 1);
        other.unwrap_or(look.race) * 2 + look.gender
    }

    /// Animations for the body, best first.
    pub fn body_clips(&self, look: &Character, parts: &Parts, motion: &str) -> Vec<String> {
        let Some((own, name)) = split_clip(self.manner(look), &parts.body[UPPER], 2) else {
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
        let mut clips = Vec::new();
        for motion in parts.hovering(motion).into_iter().chain([motion]) {
            clips.extend([&own, shared].map(|prefix| format!("{prefix}{name}{motion}")));
        }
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
        let Some((own, name)) = split_clip(self.manner(look), part, 3) else {
            return Vec::new();
        };
        if own.is_empty() {
            let motions = std::iter::once(motion).chain(self.substitutes(motion));
            return motions.map(|m| format!("{name}{m}")).collect();
        }
        let shared = if look.gender == 1 { "01" } else { "00" };
        let mut clips = Vec::new();
        for motion in parts.hovering(motion).into_iter().chain([motion]) {
            clips.extend([&own, shared].map(|prefix| format!("{prefix}{name}{motion}")));
        }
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

/// Kinds of weapons out of range count as none.
fn weapon(kind: u32) -> u32 {
    if kind < 35 { kind } else { 0 }
}

/// The hand that counts for motions (`0x8fdd60`).
fn weapon_hand(outfit: &Outfit) -> &[u32] {
    let kind = |hand: &[u32]| weapon(hand.get(2).copied().unwrap_or(0));
    let [first, second] = &outfit.hands;
    match kind(first) == 10 || (kind(second) == 0 && kind(first) != 0) {
        true => first,
        false => second,
    }
}

pub fn weapon_kind(outfit: &Outfit) -> u32 {
    weapon(weapon_hand(outfit).get(2).copied().unwrap_or(0))
}

/// The rest of `0x8f5790`. TODO: as if the option `WeaponEverVisible` were off; with it, 111 and 121 are like 112
/// and 122.
fn weapon_mode(motion: u16, kind: u32) -> u32 {
    match (motion / 100, motion) {
        _ if (24..32).contains(&kind) => 0,
        (8 | 80, _) => 3,
        (2..=4, _) if kind == 32 => 3,
        (3 | 4, _) => 0,
        (2, 200..=206) => 1,
        (2, _) => 3,
        (1, 111 | 121 | 156 | 157) => 0,
        (1, 112 | 122 | 154 | 155 | 183 | 184 | 186 | 187) => match kind {
            4 | 12 if motion < 154 => 5,
            12 | 14 | 16 | 22 | 23 | 32 => 0,
            _ => 4,
        },
        (1 | 20..=24, _) => 3,
        _ => 0,
    }
}

/// A creature can have parts of a player character, whose names already start with the prefix: the character that has
/// this prefix, and the rest of the name (`0x8fa750`, `0x8fedc0`).
pub fn borrowed(name: &str) -> Option<(Character, String)> {
    let (prefix, rest) = name
        .split_once('_')
        .filter(|(prefix, _)| prefix.len() < 3)?;
    let prefix: u32 = prefix.parse().ok()?;
    let look = Character {
        race: prefix / 2,
        gender: prefix % 2,
        ..Default::default()
    };
    Some((look, rest.to_owned()))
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
fn split_clip(kind: u32, name: &str, fields: usize) -> Option<(String, String)> {
    let head = |n: usize| {
        let end = name.match_indices('_').nth(n - 1).map(|(i, _)| i + 1);
        end.map_or_else(|| format!("{name}_"), |end| name[..end].to_owned())
    };
    Some(match unprefixed(name)? {
        // Without the prefix there is one number less.
        true => (format!("{kind:02}"), format!("_{}", head(fields - 1))),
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
    fn hands_without_a_weapon() {
        let t = tables();
        let hidden = |motion, kind| t.hidden(motion, kind).len();
        // Kind 2: seen while one stands or fights, not while one sits; in one hand for some skills.
        assert_eq!(
            ["111", "331", "135", "201", "210"].map(|m| hidden(m, 2)),
            [0, 0, 4, 3, 4]
        );
        // From the table, and not for the parts of machines.
        assert_eq!([0, 2, 26].map(|kind| hidden("9016", kind)), [4, 4, 0]);
        assert_eq!((hidden("135", 26), hidden("112", 4)), (0, 2));
        assert_eq!(motion(9016), "9016");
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
    fn a_machine_that_hovers() {
        let t = tables();
        let dem = |form| Character { form, ..look(3, 1) };
        let (id, _) = (t.picts.iter())
            .find(|(_, p)| !p.slots[HOVER].is_empty() && p.body[UPPER].is_empty())
            .expect("no legs that hover");
        let mut outfit = Outfit {
            pictures: vec![0; 14],
            hands: [vec![0; 3], vec![7, 9, 1]],
            ..Default::default()
        };
        // Only one that hovers has motions of its own.
        assert_eq!(t.set(&dem(1), &outfit), 7);
        outfit.pictures[6] = *id;
        assert_eq!((t.set(&dem(1), &outfit), t.set(&dem(0), &outfit)), (98, 7));
        outfit.pictures[8] = 1;
        assert_eq!(t.set(&dem(1), &outfit), 9);
        let parts = t.wear(&dem(1), &outfit.pictures);
        let clips = t.body_clips(&dem(1), &parts, "111");
        assert!(
            clips[1].ends_with("_900") && clips[3].ends_with("_111"),
            "{clips:?}"
        );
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
        // Like a Titania. The files of the body stay those of its race.
        let other = Character {
            wait: 2,
            ..c.clone()
        };
        let clips = t.body_clips(&other, &t.parts(&c, &DOMINION), "111");
        assert_eq!(clips, ["03_00_111", "01_00_111"]);
        assert_eq!(body_files(&other, "00_01")[0], "05_00_01.TXT");
    }
}
