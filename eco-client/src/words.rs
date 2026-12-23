//! Words that start with a slash, emotions and motions, and what Ctrl and Alt with a letter stand for.
//!
//! From eco.exe: a line `0x88ab40` with its table `0xcd1018`, sitting down `0x81ace0`, motions `0x81ab30`, emotions `0x81aac0` and `0x8c2a80`,
//! keys `0x763470` and `0x91aa50`, their tables `0x961740` and `0x761280`.

use crate::info::Texts;
use crate::look::{cell, number};
use crate::menu;
use crate::waits::{self, Wait};
use eco_assets::archive::Archive;
use eco_assets::table::parse_table;
use std::collections::HashMap;
use std::io::Result;
use std::path::Path;

/// Sits down, or gets up.
pub const SIT: u16 = 135;
/// Walks instead of running, or runs again.
pub const PACE: u16 = 1000;

#[derive(Default)]
pub struct Gesture {
    pub id: u32,
    pub name: String,
    words: [String; 2],
    pub repeat: bool,
    /// It has to be learnt, and what is said about that.
    pub learnt: bool,
    pub how: String,
    /// Where the emotion window has it; below 0 nowhere.
    pub tab: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// A page of the shortcut bar.
    Page(usize),
    /// By their names.
    Skill(String, u8),
    Item(String),
    /// The same for the job chat of this number.
    Job(usize),
    /// The window with the own values.
    Values,
    /// The small map: small, large, closed.
    Map,
    /// What the own partner does from now on.
    Order(u8),
    /// A motion with the own partner, from 0.
    Together(u32),
    /// The way to stand in this row of [`Words::waits`].
    Wait(usize),
    /// A motion that needs the secure login, and whether it goes on.
    Special(u16, bool),
    /// Known, but what it does is not here.
    Nothing,
}

/// By Alt instead of Ctrl, and the key.
pub type Keys = HashMap<(bool, char), String>;

#[derive(Default)]
pub struct Words {
    pub emotions: Vec<Gesture>,
    pub motions: Vec<Gesture>,
    pub waits: Vec<Wait>,
    /// Those of a new character.
    pub keys: Keys,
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
    ("/ui_macro", menu::MACROS),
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

/// TODO: known to the client and swallowed here, give each its meaning with what it belongs to: the camera, the settings, chat rooms, videos.
const LATER: [&str; 21] = [
    "/ui_snap",
    "/ui_default",
    "/scrshot",
    "/setrenderrange",
    "/shadowtype",
    "/outlinetype",
    "/renderlevel",
    "/snaptype",
    "/changecamera",
    "/ssmode",
    "/chatroomtitle",
    "/chatroomtext",
    "/view_mode_change",
    "/camera_move",
    "/satelite",
    "/camerahit",
    "/vc_next",
    "/vc_back",
    "/vc_play",
    "/vc_stop",
    "/vc_end",
];

fn gestures(rows: &[Vec<String>], first: usize, repeats: bool) -> Vec<Gesture> {
    // Numbers of an item, what is learnt, the gesture, its name, the time or whether it goes on, words, tab, how to learn.
    let signed = |row: &[String], i| cell(row, i).trim().parse::<i32>().unwrap_or(-1);
    let rows = rows.iter().filter(|r| number(r, first + 1) > 0);
    let gesture = |r: &Vec<String>| Gesture {
        id: number(r, first + 1),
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
pub fn keys(file: &str) -> Keys {
    let mut keys = HashMap::new();
    let mut alt = None;
    for line in file.lines().map(str::trim) {
        match line {
            "<ALT>" => alt = Some(true),
            "<CTR>" => alt = Some(false),
            // The bar is after it, in the same form.
            "</MacroCode>" => break,
            _ => {
                let key = line.strip_prefix("<CODE KEY=\"");
                let key = key.and_then(|l| l.strip_suffix("</CODE>"));
                if let Some((key, text)) = key.and_then(|l| l.split_once("\">"))
                    && let Some((alt, key)) = alt.zip(key.chars().next())
                {
                    keys.insert((alt, key), unescape(text));
                }
            }
        }
    }
    keys
}

/// The motions with the partner have these numbers in the emotion window (`0x8c2fd0`).
pub const TOGETHER: u32 = 20_000;

/// `&` comes last, or it would make others.
pub fn unescape(text: &str) -> String {
    let text = text.replace("&lt;", "<").replace("&gt;", ">");
    text.replace("&quot;", "\"").replace("&amp;", "&")
}

impl Words {
    pub fn open(data: &Path) -> Result<Self> {
        let mut archive = Archive::open(&data.join("xls/table"))?;
        let mut read = |name: &str| archive.read(name).map(Option::unwrap_or_default);
        let together = (0..5).map(|n| {
            let words = [format!("/combi{}", n + 1), String::new()];
            Gesture::new(TOGETHER + n, "", words, false)
        });
        let (waits, waiting) = waits::read(&parse_table(&read("motion_wait.csv")?));
        let motions = gestures(&parse_table(&read("motion.csv")?), 1, true);
        Ok(Self {
            emotions: gestures(&parse_table(&read("emotion.csv")?), 0, false),
            // They stand before the others.
            motions: waiting
                .into_iter()
                .chain(together)
                .chain(waits::special())
                .chain(motions)
                .collect(),
            waits,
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
            // The client cuts at every space, so that it finds no name of two words (`0x888760`, `0x888930`).
            "/useskill" => {
                let level = rest
                    .rsplit_once(' ')
                    .and_then(|(name, n)| Some((name, n.parse().ok()?)));
                let (name, level) = level.unwrap_or((rest, 1));
                Some(Word::Skill(name.to_owned(), level))
            }
            "/useitem" => {
                let name = rest.strip_prefix("body ").unwrap_or(rest);
                Some(Word::Item(name.to_owned()))
            }
            "/chat_o" => Some(Word::Mode(0)),
            "/chat_p" => Some(Word::Mode(1)),
            "/chat_r" => Some(Word::Mode(2)),
            "/chat_w" => Some(Word::Mode(3)),
            "/simple_ai" => Some(rest.trim().parse().map_or(Word::Nothing, Word::Order)),
            "/chat_c" => Some(Word::Mode(4)),
            "/chat_m" => Some(Word::Mode(5)),
            "/chat_nv" => Some(Word::Job(0)),
            "/chat_ft" => Some(Word::Job(1)),
            "/chat_su" => Some(Word::Job(2)),
            "/chat_bp" => Some(Word::Job(3)),
            "/chat_dem" => Some(Word::Job(4)),
            "/dir" => Some(match rest.trim() {
                "R" => Word::Turn(1),
                "L" => Word::Turn(-1),
                n => n.parse().map_or(Word::Nothing, |n: i32| Word::Face(n & 7)),
            }),
            _ if LATER.contains(&word) => Some(Word::Nothing),
            _ => None,
        };
        // The second one has a wide digit.
        let digit = word.strip_prefix("/combi").and_then(|n| n.parse().ok());
        let wide = word.strip_prefix("/partnermotion").and_then(|n| {
            let mut digits = n.chars();
            let digit = (digits.next()? as u32).checked_sub('\u{FF10}' as u32)?;
            digits.next().is_none().then_some(digit)
        });
        if let Some(n @ 1..=5) = digit.or(wide) {
            return Some(Word::Together(n - 1));
        }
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
        let (id, repeat) = find(&self.motions)?;
        if let Some((motion, repeat)) = waits::motion(id) {
            return Some(Word::Special(motion, repeat));
        }
        let wait = id.checked_sub(waits::FIRST).map(|n| n as usize);
        let wait = wait.filter(|n| *n < self.waits.len());
        Some(wait.map_or(Word::Motion(id as u16, repeat), Word::Wait))
    }

    /// Whose way to stand a row of the table stands for.
    pub fn waiting(&self, row: u16) -> Option<u32> {
        let found = self.waits.iter().find(|w| w.row == row);
        found.map(|w| w.race)
    }

    /// An emotion or a motion; their numbers are not the same.
    pub fn gesture(&self, id: u32) -> Option<&Gesture> {
        self.emotions
            .iter()
            .chain(&self.motions)
            .find(|g| g.id == id)
    }
}

impl Gesture {
    pub fn new(id: u32, name: &str, words: [String; 2], repeat: bool) -> Self {
        Self {
            id,
            name: name.to_owned(),
            words,
            repeat,
            ..Default::default()
        }
    }

    /// Those with the partner are only numbered (`0x8c2fd0`).
    pub fn title(&self, texts: &Texts) -> String {
        match (self.id.checked_sub(TOGETHER), waits::motion(self.id)) {
            (Some(n @ 0..5), _) => {
                let title = texts.get("GAME_PARTNERMOTION_CMD");
                title.replace("%d", &(n + 1).to_string())
            }
            (_, Some(_)) => {
                let n = self.id - waits::SPECIAL;
                texts.get(&format!("GAME_OTPMOTION{n}_CMD")).to_owned()
            }
            _ => self.name.clone(),
        }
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
        assert_eq!(words.gesture(113).unwrap().word(), "/bye");
        assert_eq!(meaning("/simple_ai 2"), Some(Word::Order(2)));
        assert_eq!(meaning("/combi1"), Some(Word::Together(0)));
        assert_eq!(meaning("/partnermotion\u{FF15}"), Some(Word::Together(4)));
        assert_eq!(meaning("/combi6"), None);
        // Case counts, and so does the whole word; anything else is for the server.
        assert_eq!((meaning("/Sit"), meaning("/sitt")), (None, None));
        assert_eq!((meaning("!go"), meaning("Hi /sit")), (None, None));
        assert_eq!(words.keys[&(false, 'S')], "/ui_skill");
        assert_eq!(words.keys[&(true, '6')], "/sit");
        assert_eq!(words.gesture(4504).unwrap().word(), "/*smile");
        let same = |g: &Gesture| words.motions.iter().any(|m| m.id == g.id);
        assert!(!words.emotions.iter().any(same));
        assert_eq!(
            meaning("/useskill Fire Bolt 3"),
            Some(Word::Skill("Fire Bolt".into(), 3))
        );
        assert_eq!(
            meaning("/useskill Heal"),
            Some(Word::Skill("Heal".into(), 1))
        );
        assert_eq!(
            meaning("/useitem body Red Apple"),
            Some(Word::Item("Red Apple".into()))
        );
        assert_eq!(meaning("/ui_sc_ctrl"), Some(Word::Page(2)));
        // Behind the four waiting motions.
        let first = words.motions.iter().skip(4);
        let first = first.map(|g| (g.id, meaning(g.word())));
        let together = (0..5).map(|n| (TOGETHER + n, Some(Word::Together(n))));
        assert!(first.take(5).eq(together));
        // They can be on the shortcut bar as well.
        let second = words.gesture(TOGETHER + 1).unwrap();
        assert_eq!(second.word(), "/combi2");
        let hidden = words.emotions.iter().filter(|g| g.tab < 0).count();
        assert_eq!((words.emotions.len() > 40, hidden), (true, 1));
        assert!(words.emotions.iter().any(|g| g.learnt && !g.how.is_empty()));
    }
}
