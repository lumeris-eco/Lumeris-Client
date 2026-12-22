//! Words that start with a slash, emotions and motions, and what Ctrl and Alt with a letter stand for.
//!
//! From eco.exe: a line `0x88ab40` with its table `0xcd1018`, sitting down `0x81ace0`, motions `0x81ab30`, emotions `0x81aac0` and `0x8c2a80`,
//! keys `0x763470` and `0x91aa50`, their tables `0x961740` and `0x761280`.

use crate::look::{cell, number};
use crate::menu;
use eco_assets::archive::Archive;
use eco_assets::table::parse_table;
use std::collections::HashMap;
use std::io::Result;
use std::path::Path;

/// Sits down, or gets up.
pub const SIT: u16 = 135;
/// Walks instead of running, or runs again.
pub const PACE: u16 = 1000;

pub struct Gesture {
    pub id: u32,
    pub motion: bool,
    pub name: String,
    words: [String; 2],
    pub repeat: bool,
    /// It has to be learnt, and what is said about that.
    pub learnt: bool,
    pub how: String,
    /// Where the emotion window has it; below 0 nowhere.
    pub tab: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Word {
    /// The same as this row of the menu.
    Menu(u16),
    Emotion(u32),
    /// And whether it goes on.
    Motion(u16, bool),
    /// Says where the character is.
    Where,
    /// Turns by this many steps of 45 degrees, or to such a direction.
    Turn(i32),
    Face(i32),
    /// Writes to everybody near, the party or the ring from now on.
    Mode(usize),
    /// The window with the own values.
    Values,
    /// The small map: small, large, closed.
    Map,
    /// Another page of the shortcut bar, or back from it.
    Page(usize),
    /// Uses a skill: its name and the level follow.
    Skill,
    /// Known, but what it does is not here.
    Nothing,
}

#[derive(Default)]
pub struct Words {
    pub emotions: Vec<Gesture>,
    pub motions: Vec<Gesture>,
    /// By Alt instead of Ctrl, and the key.
    keys: HashMap<(bool, char), String>,
}

const WINDOWS: [(&str, u16); 20] = [
    ("/ui_status", menu::STATUS),
    ("/ui_skill", menu::SKILLS),
    ("/ui_item", menu::ITEMS),
    ("/ui_equip", menu::EQUIPMENT),
    ("/ui_friend", menu::FRIENDS),
    ("/ui_quest", menu::QUEST),
    ("/ui_commentlist", 0x07),
    ("/ui_comment", 0x07),
    ("/ui_macro", 0x0A),
    ("/ui_system", menu::OPTIONS),
    ("/help", 0x0C),
    ("/ui_party", menu::PARTY),
    ("/ui_ring", menu::RING),
    ("/ui_worldmap", menu::WORLD_MAP),
    ("/ui_partner", 0x25),
    ("/ui_simple_ai", 0x26),
    ("/ui_custom_ai", 0x27),
    ("/ui_anotherbook", 0x2C),
    ("/ui_statusicon", 0x2D),
    ("/ui_title", 0x2F),
];

/// TODO: known to the client and swallowed here, give each its meaning with what it belongs to: skills and items,
/// the camera, the settings, chat rooms, videos.
const LATER: [&str; 30] = [
    "/ui_snap",
    "/ui_default",
    "/scrshot",
    "/useitem",
    "/setrenderrange",
    "/shadowtype",
    "/outlinetype",
    "/renderlevel",
    "/snaptype",
    "/changecamera",
    "/ssmode",
    "/chatroomtitle",
    "/chatroomtext",
    "/simple_ai",
    "/view_mode_change",
    "/camera_move",
    "/satelite",
    "/camerahit",
    "/vc_next",
    "/vc_back",
    "/vc_play",
    "/vc_stop",
    "/vc_end",
    "/chat_c",
    "/chat_m",
    "/chat_nv",
    "/chat_ft",
    "/chat_su",
    "/chat_bp",
    "/chat_dem",
];

fn gestures(rows: &[Vec<String>], first: usize, repeats: bool) -> Vec<Gesture> {
    // Numbers of an item, what is learnt, the gesture, its name, the time or whether it goes on, words, tab, how to learn.
    let signed = |row: &[String], i| cell(row, i).trim().parse::<i32>().unwrap_or(-1);
    let rows = rows.iter().filter(|r| number(r, first + 1) > 0);
    let gesture = |r: &Vec<String>| Gesture {
        id: number(r, first + 1),
        motion: repeats,
        name: cell(r, first + 2).to_owned(),
        repeat: repeats && number(r, first + 3) != 0,
        words: [4, 5].map(|i| cell(r, first + i).to_owned()),
        learnt: signed(r, first) >= 0,
        tab: signed(r, first + 6),
        how: cell(r, first + 7).to_owned(),
    };
    rows.map(gesture).collect()
}

/// `<CODE KEY="A">/word</CODE>` below `<ALT>` and `<CTR>`.
fn keys(file: &str) -> HashMap<(bool, char), String> {
    let mut keys = HashMap::new();
    let mut alt = None;
    for line in file.lines().map(str::trim) {
        match line {
            "<ALT>" => alt = Some(true),
            "<CTR>" => alt = Some(false),
            _ => {
                let key = line.strip_prefix("<CODE KEY=\"");
                let key = key.and_then(|l| l.strip_suffix("</CODE>"));
                if let Some((key, text)) = key.and_then(|l| l.split_once("\">"))
                    && let Some((alt, key)) = alt.zip(key.chars().next())
                {
                    keys.insert((alt, key), text.to_owned());
                }
            }
        }
    }
    keys
}

impl Words {
    pub fn open(data: &Path) -> Result<Self> {
        let mut archive = Archive::open(&data.join("xls/table"))?;
        let mut read = |name: &str| archive.read(name).map(Option::unwrap_or_default);
        Ok(Self {
            emotions: gestures(&parse_table(&read("emotion.csv")?), 0, false),
            motions: gestures(&parse_table(&read("motion.csv")?), 1, true),
            // TODO: those that the player has changed are in config/Chara1.xml, read that with the macro window.
            keys: keys(&String::from_utf8_lossy(&read("defaultmacro.csv")?)),
        })
    }

    /// What a line stands for, by its first word; None is something to say.
    pub fn meaning(&self, line: &str) -> Option<Word> {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        if !word.starts_with('/') {
            return None;
        }
        if let Some((_, row)) = WINDOWS.iter().find(|(name, _)| *name == word) {
            return Some(Word::Menu(*row));
        }
        let direct = match word {
            "/where" => Some(Word::Where),
            "/ui_main" => Some(Word::Values),
            "/ui_map" => Some(Word::Map),
            "/ui_sc_def" => Some(Word::Page(0)),
            "/ui_sc_alt" => Some(Word::Page(1)),
            "/ui_sc_ctrl" => Some(Word::Page(2)),
            "/useskill" => Some(Word::Skill),
            "/chat_o" => Some(Word::Mode(0)),
            "/chat_p" => Some(Word::Mode(1)),
            "/chat_r" => Some(Word::Mode(2)),
            "/chat_w" => Some(Word::Mode(3)),
            "/dir" => Some(match rest.trim() {
                "R" => Word::Turn(1),
                "L" => Word::Turn(-1),
                n => n.parse().map_or(Word::Nothing, |n: i32| Word::Face(n & 7)),
            }),
            _ if LATER.contains(&word) => Some(Word::Nothing),
            _ => None,
        };
        if direct.is_some() {
            return direct;
        }
        let find = |list: &[Gesture]| {
            let found = list.iter().find(|g| g.words.iter().any(|w| w == word));
            found.map(|g| (g.id, g.repeat))
        };
        if let Some((id, _)) = find(&self.emotions) {
            return Some(Word::Emotion(id));
        }
        find(&self.motions).map(|(id, repeat)| Word::Motion(id as u16, repeat))
    }

    /// The gesture in a slot.
    pub fn gesture(&self, key: u32) -> Option<&Gesture> {
        let mut all = self.emotions.iter().chain(&self.motions);
        all.find(|g| g.key() == key)
    }

    /// What a key stands for with Alt, or with Ctrl.
    pub fn key(&self, alt: bool, key: char) -> Option<&str> {
        let text = self.keys.get(&(alt, key.to_ascii_uppercase()))?;
        (!text.is_empty()).then_some(text)
    }
}

/// In the number of a motion in a slot, see [`Gesture::key`].
const MOTION: u32 = 1 << 31;

impl Gesture {
    /// What it is called in a slot.
    pub fn key(&self) -> u32 {
        self.id | if self.motion { MOTION } else { 0 }
    }

    pub fn word(&self) -> &str {
        &self.words[0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_have_a_meaning() {
        let words = Words::open(Path::new("../../data")).unwrap();
        let meaning = |line| words.meaning(line);
        assert_eq!(meaning("/ui_item"), Some(Word::Menu(menu::ITEMS)));
        assert_eq!(meaning("/*smile"), Some(Word::Emotion(4504)));
        assert_eq!(meaning("/sit"), Some(Word::Motion(SIT, false)));
        assert_eq!(meaning("/bye now"), Some(Word::Motion(113, true)));
        assert_eq!(meaning("/move"), Some(Word::Motion(PACE, false)));
        assert_eq!(meaning("/dir L"), Some(Word::Turn(-1)));
        assert_eq!(meaning("/ui_sc_ctrl"), Some(Word::Page(2)));
        let bye = words.motions.iter().find(|g| g.id == 113).unwrap();
        assert_eq!(words.gesture(bye.key()).unwrap().word(), "/bye");
        // Case counts, and so does the whole word; anything else is for the server.
        assert_eq!((meaning("/Sit"), meaning("/sitt")), (None, None));
        assert_eq!((meaning("!go"), meaning("Hi /sit")), (None, None));
        assert_eq!(words.key(false, 's'), Some("/ui_skill"));
        assert_eq!(words.key(true, '6'), Some("/sit"));
        assert_eq!(words.key(false, '9'), None);
        let hidden = words.emotions.iter().filter(|g| g.tab < 0).count();
        assert_eq!((words.emotions.len() > 40, hidden), (true, 1));
        assert!(words.emotions.iter().any(|g| g.learnt && !g.how.is_empty()));
    }
}
