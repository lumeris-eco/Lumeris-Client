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
const MINI_MAP: u16 = 0xBE;

/// The windows that have a place of their own, by the names of the original.
const SECTIONS: [(u16, &str); 19] = [
    (0x76, "MainWin"),
    (0x77, "LogWin"),
    (MINI_MAP, "MiniMap"),
    (0x24E, "WorldMap"),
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
    (0x726, "EmotionWin"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    /// Of the right edge for the small map, which grows to the left, and of the small equipment window.
    at: (i32, i32),
    size: Option<(i32, i32)>,
    locked: bool,
    open: bool,
}

// TODO: whether a window was large or small is not kept (`Style`), add it when that is missed.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Places(BTreeMap<u16, Place>);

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
        Self(places.collect())
    }

    pub fn write(&self) -> Vec<(&'static str, &'static str, String)> {
        let mut values = Vec::new();
        for (id, section) in SECTIONS {
            let Some(place) = self.0.get(&id) else {
                continue;
            };
            let mut put = |key, n: i32| values.push((section, key, n.to_string()));
            put("px", place.at.0);
            put("py", place.at.1);
            if let Some((width, height)) = place.size {
                put("cx", width);
                put("cy", height);
            }
            put("Mousepass", place.locked.into());
            put("visible", place.open.into());
        }
        values
    }

    /// Puts a window that opens where it was before.
    pub fn apply(&self, window: &mut Window) {
        let Some(place) = self.0.get(&window.id) else {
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
        let place = Place {
            at: (window.at.0 + edge, window.at.1),
            size: (window.limits.is_some() && !SHOPS.contains(&window.id)).then_some(window.size),
            locked: window.locked,
            open: open && !window.hidden,
        };
        self.0.insert(window.id, place);
    }

    pub fn was_open(&self, window: u16) -> bool {
        self.0.get(&window).is_some_and(|place| place.open)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        // The large one goes to the left of where the small one was. Shops open as large as ever.
        desktop.open(window(EQUIPMENT, (500, 60), None));
        desktop.window(EQUIPMENT).unwrap().size = (SLENDER + 70, 308);
        desktop.open(window(SHOPS[0], (70, 80), Some([90, 400, 40, 400])));
        // Of no account.
        desktop.open(window(1, (0, 0), None));
        desktop.close(QUEST);
        let written = desktop.keep().write();
        assert!(written.contains(&("MiniMap", "px", "1000".into())));
        assert!(written.contains(&("EquipWin", "px", "570".into())));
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
