//! Where the windows of a map were, from one start to the next.
//!
//! From eco.exe: `0x980e00`, `0x980710` and `0x9810f0`, what was open `0x76a920`. The client keeps this in `ecownd.ini`. That file stays as it is:
//! the same sections and keys are in the settings of this client.

use crate::ui::Window;
use std::collections::BTreeMap;

pub const ITEMS: u16 = 0x32;
pub const EQUIPMENT: u16 = 0x38;
pub const QUEST: u16 = 0xE6;
pub const SKILLS: u16 = 0x190;
pub const STATUS: u16 = 0x82;
/// They only keep their place.
const SHOPS: [u16; 2] = [0x210, 0x211];
/// How wide the small equipment window is, which the large one grows from to the left.
const SLENDER: i32 = 148;
/// How much wider the large one is.
const BROADER: i32 = 210;
const MINI_MAP: u16 = 0xBE;
const EMOTIONS: u16 = 0x726;
/// Items to possess, and one of them.
pub const CATALOGUE: u16 = 0x2B8E;
pub const ABOUT: u16 = 0x2B8F;
const MAIN: u16 = 0x76;

/// The windows that have a place of their own, by the names of the original.
const SECTIONS: [(u16, &str); 63] = [
    (MAIN, "MainWin"),
    (0x300C, "ShortcutMenuWin"),
    (0x77, "LogWin"),
    (0x20, "LineChat"),
    (MINI_MAP, "MiniMap"),
    (0x24E, "WorldMap"),
    (crate::goals::STORY, "StoryFieldInfo"),
    (crate::scene::WINDOW, "AnotherTalkWin"),
    (ITEMS, "ItemWin"),
    (EQUIPMENT, "EquipWin"),
    (QUEST, "QuestWin"),
    (900, "FriendWin"),
    (0x200, "TalkWin"),
    (0x201, "ChoiceWin"),
    (0x276, "TradeWnd"),
    (STATUS, "StatusWin"),
    (SKILLS, "SkillWin"),
    (SHOPS[0], "ShopBuyWnd"),
    (SHOPS[1], "ShopSellWnd"),
    (0x212, "WarehouseWin"),
    (0x1C2, "Shortcut"),
    (0x3A4, "BtlStatusWin"),
    (crate::boosts::WINDOW, "BonusStateWin"),
    (EMOTIONS, "EmotionWin"),
    (CATALOGUE, "TransCatalogWin"),
    (ABOUT, "TransStatusWin"),
    (crate::partner_ui::DETAIL, "PartnerDetailWin"),
    (crate::custom_ui::CUSTOM, "AICustomSetWin"),
    (crate::easy_ai::EASY, "SimpleAISetWin"),
    (0x640, "StallSetWnd"),
    (0x654, "StallSellWnd"),
    (701, "GolemShop"),
    (700, "GolemSellShop"),
    (702, "GolemHockSet"),
    (0x2EE, "GolemHock"),
    (0x104, "MissionWin"),
    (0x1F40, "EventNaviWin"),
    (0x1FA4, "NavigationWin"),
    (12_000, "AutoRunWin"),
    (0x3B6, "MailWin"),
    (0x13F3, "GiftIconWin"),
    (0x3070, "GiftReadWin"),
    (0x6A4, "RecruitWin"),
    (0x6F6, "RecruitSetWin"),
    (0x283C, "MonsterGuideWin"),
    (0x286E, "MonsterGuideSearchWin"),
    (0x744, "Stamp"),
    (0xC26, "FlyingGardenEQ"),
    (crate::worn::LOOK, "CharaEquipInfoWin"),
    (crate::recipe_ui::RECIPE, "RecipeWin"),
    (crate::exchange::WINDOW, "ItemExChgWin"),
    (0xD48, "ChargeShopWin"),
    (0x3458, "PointShopWin"),
    (0xC1C, "FlyingGarden"),
    (0xC21, "FlyingGardenWH"),
    (3000, "FurnitureSetWin"),
    (0x2C24, "FurnitureListWin"),
    (0x2C25, "FurnitureListIconWin"),
    (crate::faction::WINDOW, "MilitaryGageWin"),
    (crate::recycle::GAUGE, "RecycleWin"),
    (crate::icons::WINDOW, "StatusIconWin"),
    (crate::defence::GAUGE, "RecaptureGaugeWin"),
    (crate::defence::ORDERS, "WarOrderWin"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    /// Of the right edge for the small map, which grows to the left, and of the small equipment window.
    at: (i32, i32),
    size: Option<(i32, i32)>,
    locked: bool,
    open: bool,
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Places {
    windows: BTreeMap<u16, Place>,
    pub folds: Folds,
}

/// What is folded. The original has these in `eco.ini`, without a row in the settings window (`0x87fa20`).
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Folds {
    /// The main window is a flat bar, and where it goes when it is not. Bit 4 of `MainWinType`.
    pub main: Option<(i32, i32)>,
    pub elements: bool,
    /// The menu, and that it is to the right of its round button.
    pub menu: bool,
    pub menu_right: bool,
    /// The equipment window is the large one.
    pub equipment: bool,
    /// The emotion window is the small one, and how large the form is that it does not have now (`0x6bad50`).
    pub emotions: bool,
    pub other_emotions: Option<(i32, i32)>,
}

/// The lines about how large a window is.
fn size(
    section: &'static str,
    size: Option<(i32, i32)>,
) -> impl Iterator<Item = (&'static str, &'static str, String)> {
    let both = size.map(|(w, h)| [("cx", w), ("cy", h)]);
    both.into_iter()
        .flatten()
        .map(move |(key, n)| (section, key, n.to_string()))
}

impl Places {
    /// `get`: the value of a key in a section.
    pub fn read(get: impl Fn(&str, &str) -> Option<String>) -> Self {
        let places = SECTIONS.iter().filter_map(|&(id, section)| {
            let number = |key| get(section, key)?.parse::<i32>().ok();
            let place = Place {
                at: (number("px")?, number("py")?),
                size: number("cx").zip(number("cy")),
                locked: number("Mousepass") == Some(1),
                open: number("visible").unwrap_or(i32::from(id == MINI_MAP)) == 1,
            };
            Some((id, place))
        });
        let mut windows: BTreeMap<_, _> = places.collect();
        let number = |section, key| get(section, key).and_then(|n| n.parse::<i32>().ok());
        let on = |section, key| number(section, key).unwrap_or(0) != 0;
        let flat = number("Env", "MainWinType").unwrap_or(0) & 4 != 0;
        let main = windows.get(&MAIN).map_or((5, 5), |place| place.at);
        // A window that was closed starts small.
        let open = windows.get(&EQUIPMENT).is_some_and(|w| w.open);
        let equipment = open && on("EquipWin", "Style");
        if let Some(place) = windows.get_mut(&EQUIPMENT).filter(|_| equipment) {
            place.at.0 = place.at.0.saturating_add(BROADER);
        }
        // `EmotionWin` has the small size, `EmotionWinEx` the large one.
        let emotions = number("EmotionWin", "Style") == Some(0);
        let mut other_emotions = number("EmotionWinEx", "cx").zip(number("EmotionWinEx", "cy"));
        if let Some(place) = windows.get_mut(&EMOTIONS).filter(|_| !emotions) {
            std::mem::swap(&mut place.size, &mut other_emotions);
        }
        let folds = Folds {
            main: flat.then_some(main),
            elements: on("Render", "AttriWinType"),
            menu: on("Render", "SCMenuWinType"),
            menu_right: on("Render", "SCMenuWinSide"),
            equipment,
            emotions,
            other_emotions,
        };
        Self { windows, folds }
    }

    pub fn write(&self) -> Vec<(&'static str, &'static str, String)> {
        let mut values = Vec::new();
        let folds = &self.folds;
        for (id, section) in SECTIONS {
            let Some(mut place) = self.windows.get(&id).copied() else {
                continue;
            };
            if id == EMOTIONS && !folds.emotions {
                let large = std::mem::replace(&mut place.size, folds.other_emotions);
                values.extend(size("EmotionWinEx", large));
            } else if id == EMOTIONS {
                values.extend(size("EmotionWinEx", folds.other_emotions));
            } else if id == EQUIPMENT && folds.equipment {
                place.at.0 -= BROADER;
            }
            let mut put = |key, n: i32| values.push((section, key, n.to_string()));
            put("px", place.at.0);
            put("py", place.at.1);
            put("Mousepass", place.locked.into());
            put("visible", place.open.into());
            values.extend(size(section, place.size));
        }
        let mut put = |section, key, n: i32| values.push((section, key, n.to_string()));
        put("Env", "MainWinType", 4 * i32::from(folds.main.is_some()));
        put("Render", "AttriWinType", folds.elements.into());
        put("Render", "SCMenuWinType", folds.menu.into());
        put("Render", "SCMenuWinSide", folds.menu_right.into());
        put("EquipWin", "Style", folds.equipment.into());
        put("EmotionWin", "Style", (!folds.emotions).into());
        values
    }

    /// Puts a window that opens where it was before.
    pub fn apply(&self, window: &mut Window) {
        let Some(place) = self.windows.get(&window.id) else {
            return;
        };
        if let (Some([least, most, low, high]), Some((width, height))) = (window.limits, place.size)
        {
            window.size = (width.min(most).max(least), height.min(high).max(low));
        }
        (window.at, window.locked) = (place.at, place.locked);
        if window.id == MINI_MAP {
            window.at.0 = window.at.0.saturating_sub(window.size.0);
            window.hidden = !place.open;
        }
    }

    pub fn note(&mut self, window: &Window, open: bool) {
        if !SECTIONS.iter().any(|(id, _)| *id == window.id) {
            return;
        }
        let edge = match window.id {
            MINI_MAP => window.size.0,
            EQUIPMENT => (window.size.0 - SLENDER).max(0),
            _ => 0,
        };
        let mut place = Place {
            at: (window.at.0 + edge, window.at.1),
            size: window.limits.is_some().then_some(window.size),
            locked: window.locked,
            open: open && !window.hidden,
        };
        // Of the flat bar only where the window was before (`0x76a6a0`).
        if let (MAIN, Some(at)) = (window.id, self.folds.main) {
            place.at = at;
        }
        self.windows.insert(window.id, place);
    }

    pub fn was_open(&self, window: u16) -> bool {
        self.windows.get(&window).is_some_and(|place| place.open)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;

    /// Every source file with its name, without spaces and tests.
    fn sources(folder: &Path, all: &mut Vec<(String, String)>) {
        for file in std::fs::read_dir(folder).unwrap() {
            let path = file.unwrap().path();
            if path.is_dir() {
                sources(&path, all);
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let code = text.split("#[cfg(test)]").next().unwrap();
            let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
            all.push((name, code.split_whitespace().collect()));
        }
    }

    /// Whether a file opens, looks for or closes a window by this name.
    fn is_window(code: &str, name: &str) -> bool {
        let opened = [
            format!("Window{{id:{name},"),
            format!("question({name},"),
            format!("list({name},"),
        ];
        let used = ["window", "close", "take", "show", "hide"].map(|f| format!(".{f}({name})"));
        let mut lists = code.split("WINDOWS:").skip(1);
        opened.iter().chain(&used).any(|s| code.contains(s))
            || lists.any(|l| {
                let list = l.split_once('=').map_or("", |(_, l)| l);
                let list = list.split(';').next().unwrap();
                list.split(['[', ']', ',', '.', '=']).any(|n| n == name)
            })
    }

    /// Two features with one number would close each other's windows and take each other's clicks.
    #[test]
    fn no_two_windows_have_the_same_number() {
        let mut files = Vec::new();
        sources(Path::new("src"), &mut files);
        // The screens before the map have a desktop of their own.
        files.retain(|(name, _)| !matches!(name.as_str(), "select_ui" | "create_ui" | "login_ui"));
        let mut owners = BTreeMap::<u16, Vec<String>>::new();
        for (file, code) in &files {
            for line in code.split("const").skip(1) {
                let line = line.split(';').next().unwrap();
                let Some((name, number)) = line.split_once(":u16=") else {
                    continue;
                };
                let number = number.replace('_', "");
                let number = match number.strip_prefix("0x") {
                    Some(hex) => u16::from_str_radix(hex, 16),
                    None => number.parse(),
                };
                let elsewhere = format!("{file}::{name}");
                if let Ok(number) = number
                    && files
                        .iter()
                        .any(|(f, code)| is_window(code, if f == file { name } else { &elsewhere }))
                {
                    owners.entry(number).or_default().push(elsewhere);
                }
            }
        }
        assert!(owners.len() > 140, "{}", owners.len());
        owners.retain(|_, names| names.len() > 1);
        assert!(owners.is_empty(), "{owners:?}");
        let numbers: BTreeSet<_> = SECTIONS.iter().map(|s| s.0).collect();
        let names: BTreeSet<_> = SECTIONS.iter().map(|s| s.1).collect();
        assert_eq!([numbers.len(), names.len()], [SECTIONS.len(); 2]);
    }
    use crate::ui::Desktop;

    #[test]
    fn windows_come_back() {
        let mut desktop = Desktop::default();
        desktop.resize((1024, 768));
        let window = |id, at, limits| Window {
            id,
            at,
            size: (100, 50),
            limits,
            ..Default::default()
        };
        desktop.open(window(ITEMS, (10, 20), Some([90, 400, 40, 400])));
        desktop.window(ITEMS).unwrap().size = (300, 200);
        desktop.open(window(QUEST, (30, 40), None));
        desktop.put_behind(window(MINI_MAP, (900, 86), None));
        // The large one goes to the left of where the small one was.
        desktop.open(window(EQUIPMENT, (500, 60), None));
        desktop.window(EQUIPMENT).unwrap().size = (SLENDER + 70, 308);
        desktop.open(window(SHOPS[0], (70, 80), None));
        // Of no account.
        desktop.open(window(1, (0, 0), None));
        desktop.close(QUEST);
        desktop.put_behind(window(MAIN, (0, 747), None));
        desktop.places.folds = Folds {
            main: Some((2, 3)),
            menu: true,
            equipment: true,
            other_emotions: Some((130, 140)),
            ..Default::default()
        };
        desktop.open(window(EMOTIONS, (1, 2), Some([424, 424, 128, 424])));
        desktop.window(EMOTIONS).unwrap().size = (424, 300);
        let written = desktop.keep().write();
        assert!(written.contains(&("MainWin", "py", "3".into())));
        assert!(written.contains(&("MiniMap", "px", "1000".into())));
        assert!(written.contains(&("EquipWin", "px", "360".into())));
        assert!(written.contains(&("EmotionWin", "cx", "130".into())));
        assert!(written.contains(&("EmotionWinEx", "cy", "300".into())));
        assert!(!written.iter().any(|v| (v.0, v.1) == ("ShopBuyWnd", "cx")));
        let places = Places::read(|section, key| {
            let found = written.iter().find(|(s, k, _)| (*s, *k) == (section, key));
            found.map(|(.., value)| value.clone())
        });
        assert_eq!(places, desktop.keep());
        assert!(places.was_open(ITEMS) && !places.was_open(QUEST));

        let mut desktop = Desktop::default();
        desktop.resize((1024, 768));
        desktop.places = places;
        desktop.open(window(ITEMS, (0, 0), Some([90, 400, 40, 100])));
        let window = desktop.window(ITEMS).unwrap();
        assert_eq!((window.at, window.size), ((10, 20), (300, 100)));
    }
}
