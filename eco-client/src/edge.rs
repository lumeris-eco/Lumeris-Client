//! What stays at the right edge of a map: the airship and the small map to click on, and in the corner the elements that
//! the character attacks and defends with.
//!
//! From eco.exe: airship `0x787250`, `0x791240`, `0x78d380`, `0x78dba0` and `0x78e1f0`, map `0x7872f0` and `0x78d190`, elements `0x64b870`,
//! `0x64bbc0`, `0x64bd40`, `0x64bdd0` and `0x64bb70`.

use crate::bag::Bag;
use crate::bar;
use crate::info::Texts;
use crate::ui::{Art, Command, Control, Desktop, Kind, Sheet, Sprite, Window};
use crate::values::Values;

/// `0xbf` for both in the original, which is a question of [`crate::autorun`] here.
const MAP: u16 = 0xBF1;
const AIRSHIP: u16 = 0xBF2;
const ELEMENTS: u16 = 0x24B8;
pub const WINDOWS: [u16; 3] = [MAP, AIRSHIP, ELEMENTS];

const USE: u16 = 0x17E;
const DETAIL: u16 = 0x1D4C;
const FOLD: u16 = 0x24B9;

/// The two items that call an airship.
const KEYS: [u32; 2] = [10_022_700, 10_022_701];

/// `0xa81` and what follows, on [`Sheet::Digits`], in the order of the server.
const PICTURES: [(i32, i32); 7] = [
    (80, 73),
    (0, 73),
    (40, 113),
    (40, 73),
    (0, 113),
    (40, 33),
    (0, 33),
];

/// What a click comes to.
pub enum Deed {
    /// An item in the bag is to be used.
    Use(u32),
    /// The name of a text to say.
    Line(&'static str),
    Map,
    Status,
}

#[derive(Default)]
pub struct Edge {
    /// Which of the two keys is used.
    key: Option<usize>,
    /// The airship can be called on this map.
    pub garden: bool,
}

/// The greatest, and of the same the first; without any the neutral one.
fn strongest(row: &[i16; 7]) -> usize {
    (1..7).fold(0, |best, i| if row[i] > row[best] { i } else { best })
}

impl Edge {
    fn look(&mut self, bag: &Bag, lit: bool) -> (i32, i32) {
        let has = KEYS.map(|kind| bar::item(kind, bag).is_some());
        self.key = match has {
            [false, false] => None,
            [true, true] => self.key.or(Some(0)),
            [_, second] => Some(second.into()),
        };
        match (self.key, self.garden) {
            (None, _) => (208, 220),
            (Some(key), true) => (48 + 30 * i32::from(lit), 160 + 30 * key as i32),
            (Some(key), false) => (48 + 30 * key as i32, 220),
        }
    }

    /// Just before they are drawn.
    pub fn prepare(&mut self, desktop: &mut Desktop, bag: &Bag, values: &Values, texts: &Texts) {
        for id in WINDOWS {
            if desktop.window(id).is_none() {
                desktop.put_behind(Window {
                    id,
                    bare: true,
                    whole: true,
                    no_tabs: true,
                    ..Default::default()
                });
            }
        }
        let (width, height) = desktop.size;
        let folded = desktop.places.folds.elements;
        let lit = desktop.under().is_some_and(|(id, _)| id == AIRSHIP);
        if let Some(window) = desktop.window(AIRSHIP) {
            (window.at, window.size) = ((width - 31, 20), (30, 30));
            let look = self.look(bag, lit);
            let tip = texts.get("GAME_FGARDEN_ICON_TIP").to_owned();
            window.controls = vec![
                Control::button(USE, [0, 0, 30, 30], Sheet::Title, look).looks([0; 5]),
                Control {
                    id: 0,
                    rect: [0, 0, 30, 30],
                    kind: Kind::Tip(tip),
                },
            ];
        }
        if let Some(window) = desktop.window(MAP) {
            (window.at, window.size) = ((width - 27, 50), (25, 26));
            let button = Control::button(USE, [0, 0, 25, 26], Sheet::Digits, (200, 0));
            window.controls = vec![button.looks([0; 5])];
        }
        if let Some(window) = desktop.window(ELEMENTS) {
            let small = |id, x, y, u, v| Control::button(id, [x, y, 20, 20], Sheet::Digits, (u, v));
            if folded {
                (window.at, window.size) = ((width - 22, height - 22), (20, 20));
                window.art.clear();
                window.controls = vec![small(FOLD, 0, 0, 220, 57).looks([0; 5])];
                return;
            }
            (window.at, window.size) = ((width - 141, height - 111), (139, 109));
            let part = |u, v, w, h, at| Art::Sprite(Sprite(Sheet::Digits, [u, v, w, h]), at);
            let [attack, defence] = values.elements.each_ref().map(|r| PICTURES[strongest(r)]);
            window.art = vec![
                part(117, 147, 139, 109, (0, 0)),
                part(attack.0, attack.1, 40, 40, (53, 61)),
                part(defence.0, defence.1, 40, 40, (92, 28)),
                part(220, 26, 20, 20, (32, 83)),
                part(200, 26, 20, 20, (116, 6)),
            ];
            window.controls = vec![
                small(DETAIL, 95, 86, 80, 121).looks([0, 10, 0, 20, 0]),
                small(FOLD, 116, 86, 220, 77).looks([0; 5]),
            ];
        }
    }

    /// The right button changes to the other key, if there are both.
    pub fn right_click(&mut self, desktop: &Desktop, bag: &Bag) {
        if desktop.under().is_some_and(|(id, _)| id == AIRSHIP)
            && KEYS.iter().all(|&kind| bar::item(kind, bag).is_some())
        {
            self.key = self.key.map(|key| 1 - key);
        }
    }

    pub fn command(&self, command: Command, desktop: &mut Desktop, bag: &Bag) -> Option<Deed> {
        desktop.leave();
        match command {
            (MAP, _) => Some(Deed::Map),
            (AIRSHIP, _) => Some(match self.key {
                None => Deed::Line("GAME_FGARDEN_ICON_ERROR2"),
                Some(_) if !self.garden => Deed::Line("GAME_FGARDEN_ICON_ERROR"),
                Some(key) => Deed::Use(bar::item(KEYS[key], bag)?),
            }),
            (_, DETAIL) => Some(Deed::Status),
            _ => {
                let folded = &mut desktop.places.folds.elements;
                *folded = !*folded;
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_protocol::item::Item;

    #[test]
    fn the_airship_goes_by_its_keys() {
        let (mut edge, mut bag, mut desktop) =
            (Edge::default(), Bag::default(), Desktop::default());
        let mut use_it = |edge: &mut Edge, bag: &Bag| {
            let look = edge.look(bag, false);
            let deed = edge.command((AIRSHIP, USE), &mut desktop, bag);
            let deed = match deed {
                Some(Deed::Line(name)) => Err(name),
                Some(Deed::Use(id)) => Ok(id),
                _ => panic!(),
            };
            (look, deed)
        };
        let none = use_it(&mut edge, &bag);
        assert_eq!(none, ((208, 220), Err("GAME_FGARDEN_ICON_ERROR2")));
        let key = |id, kind| Item {
            id,
            kind,
            ..Default::default()
        };
        bag.items.push(key(7, KEYS[1]));
        let elsewhere = use_it(&mut edge, &bag);
        assert_eq!(elsewhere, ((78, 220), Err("GAME_FGARDEN_ICON_ERROR")));
        edge.garden = true;
        // The one that was there stays when the other comes.
        bag.items.push(key(8, KEYS[0]));
        assert_eq!(use_it(&mut edge, &bag), ((48, 190), Ok(7)));
    }

    #[test]
    fn the_first_of_the_strongest_shows() {
        assert_eq!(strongest(&[0; 7]), 0);
        assert_eq!(strongest(&[0, 5, 9, 9, 0, 0, 1]), 2);
        assert_eq!(strongest(&[-1, -1, -1, -1, -1, -1, 3]), 6);
    }
}
