//! The window with all conditions of a search at once.
//!
//! From eco.exe: window `0x7954d0`, what it shows `0x79dd40`, its commands `0x798980`, menus `0x7946f0` and `0x79c550`, searching `0x79d130`.

use super::{Lairs, Note, Search, elements, kind_name};
use crate::info::Texts;
use crate::journey::{Deed, frame};
use crate::look::Tables;
use crate::stock::cross;
use crate::text::{BROWN, DARK_BROWN};
use crate::ui::{At, Control, Desktop, Font, Input, Kind, Painter, Sheet, text};

pub const FINDER: u16 = 0x286E;
/// Opens it, from the note.
pub const OPEN: u16 = 0x2850;
/// Menus of the areas, of their parts and of the maps there.
pub const AREAS: u16 = 0x2875;
pub const MAPS: u16 = 0x2877;

pub const NAME: u16 = 0x286F;
pub const ITEM: u16 = 0x2870;
const OWN_LEVEL: u16 = 0x2871;
/// The numbers of these two are not known.
pub const LOW: u16 = 0x2872;
pub const HIGH: u16 = 0x2873;
const TYPE: u16 = 0x2874;
const ELEMENTS: u16 = 0x2878;
const BACK: u16 = 0x287F;
const OWN_MAP: u16 = 0x2880;
const SEARCH: u16 = 0x2881;
const RESET: u16 = 0x2882;
const SAVE: u16 = 0x2883;
const SIZE: (i32, i32) = (398, 250);

/// What the menu `id` has to choose from, after the row for all of it.
fn places<'a>(id: u16, typed: &Search, lairs: &'a Lairs, texts: &'a Texts) -> Vec<(String, u32)> {
    let mut rows: Vec<(String, u32)> = Vec::new();
    for &map in &lairs.order {
        let (area, part, _) = &lairs.areas[&map];
        let name = match id {
            AREAS => area.clone(),
            _ if *area != typed.area => continue,
            MAPS if *part != typed.part => continue,
            MAPS => texts.map(map),
            _ => part.clone(),
        };
        if id == MAPS || rows.iter().all(|row| row.0 != name) {
            rows.push((name, map));
        }
    }
    rows
}

impl Note {
    pub(super) fn open_finder(&mut self, desktop: &mut Desktop, texts: &Texts) {
        let title = texts.get("GAME_MONSTERGUIDESEARCHWND_TITTLE");
        let window = frame(desktop, FINDER, SIZE, title, None);
        desktop.close(FINDER);
        desktop.open(window);
    }

    /// A row of a menu was chosen; 0 stands for all.
    pub fn place(&mut self, menu: u16, row: u32, lairs: &Lairs) {
        let typed = &mut self.typed;
        let place = lairs.areas.get(&row).cloned();
        let (area, part, _) = place.unwrap_or_default();
        typed.map = None;
        match menu {
            AREAS => (typed.area, typed.part) = (area, String::new()),
            MAPS => typed.map = (row > 0).then_some(row),
            _ => typed.part = part,
        }
    }

    pub(super) fn find(
        &mut self,
        control: u16,
        desktop: &mut Desktop,
        (map, level): (u32, u32),
        tables: &Tables,
        texts: &Texts,
    ) -> Option<Deed> {
        let lairs = &tables.lore.lairs;
        match control {
            crate::ui::CLOSE => desktop.close(FINDER),
            OWN_LEVEL => self.typed.levels = super::around(level),
            TYPE => return Some(super::types(texts)),
            menu @ AREAS..=MAPS => {
                let all = if menu == AREAS { "ALLAREA" } else { "ALLMAP" };
                let all = texts.get(&format!("GAME_MONSTERGUIDEWND_MAP_{all}"));
                let mut rows = vec![(all.to_owned(), 0)];
                rows.extend(places(menu, &self.typed, lairs, texts));
                return Some(Deed::Menu(menu, rows));
            }
            element @ ELEMENTS..BACK => self.typed.elements ^= 1 << (element - ELEMENTS),
            // They are kept until the client ends, not in a file.
            SAVE => self.saved = self.typed.clone(),
            BACK => self.typed = self.saved.clone(),
            OWN_MAP => self.typed.stand_on(map, lairs),
            SEARCH if self.memo.editing => {
                return Some(Deed::Message("GAME_MONSTERGUIDEWND_EDITING_ERR2"));
            }
            SEARCH => return self.search(self.typed.clone(), lairs, tables),
            RESET => self.typed = Search::default(),
            _ => {}
        }
        None
    }

    pub(super) fn fill_finder(&self, desktop: &mut Desktop, texts: &Texts, painter: &Painter) {
        let Some(window) = desktop.window(FINDER) else {
            return;
        };
        let typed = &self.typed;
        let word = |key: &str| texts.get(&format!("GAME_MONSTERGUIDEWND_{key}"));
        let put = |x, y, w, line: &str, color, at| {
            text(painter, [x, y, w, 12], Font::Small, line, color, at)
        };
        let mut art = Vec::new();
        for n in 0..6 {
            let tag = word(&format!("SEARCH_{n}"));
            art.push(put(20, 48 + 20 * n, 72, tag, DARK_BROWN, At::Shade));
        }
        art.push(put(136, 48, 12, "~", BROWN, At::Left));
        let white = super::WHITE;
        let all = |name: &str, all| match name {
            "" => word(all).to_owned(),
            name => name.to_owned(),
        };
        let map = typed.map.map_or(String::new(), |map| texts.map(map));
        let rows = [
            (128, 48, kind_name(typed.kind, texts).to_owned()),
            (148, 240, all(&typed.area, "MAP_ALLAREA")),
            (168, 240, all(&typed.part, "MAP_ALLMAP")),
            (188, 240, all(&map, "MAP_ALLMAP")),
        ];
        let mut controls = Vec::new();
        for ((y, width, line), id) in rows.into_iter().zip(TYPE..) {
            art.push(put(107, y, width, &line, white, At::Shade));
            // Four to the right and down, as with all buttons here.
            let at = if id == TYPE {
                (160, y + 4)
            } else {
                (352, y + 3)
            };
            let more = Control::button(id, [at.0, at.1, 14, 14], Sheet::Arrows, (54, 160));
            controls.push(more.looks([0, 1, 2, 3, 0]));
        }
        let field = |id, [x, y, width]: [i32; 3], most, line: &str| {
            let mut input = Input::plain(most, &painter.small);
            (input.ascii, input.digits) = (false, most == 3);
            input.set(line);
            let kind = Kind::Input(input);
            let rect = [x, y, x + width, y + 16];
            Control { id, rect, kind }
        };
        let [low, high] = typed.levels.map(|n| n.to_string());
        controls.extend([
            field(LOW, [107, 48, 30], 3, &low),
            field(HIGH, [161, 48, 30], 3, &high),
            field(NAME, [107, 68, 204], 16, &typed.name),
            field(ITEM, [107, 88, 228], 18, &typed.item),
        ]);
        let own = Control::button(OWN_LEVEL, [204, 49, 14, 14], Sheet::Worlds, (0, 224));
        controls.push(own.looks([0, 10, 20, 30, 0]));
        controls.extend(elements(ELEMENTS, (111, 112), typed.elements));
        for (id, x, y, sheet, from, on) in [
            (BACK, 17, 23, Sheet::Worlds, (80, 96), true),
            (OWN_MAP, 107, 23, Sheet::Worlds, (160, 96), self.here),
            (SEARCH, 211, 217, Sheet::Worlds, (80, 160), true),
            (RESET, 301, 217, Sheet::Places, (0, 0), true),
            (SAVE, 17, 217, Sheet::Worlds, (0, 96), true),
        ] {
            controls.push(Control::button(id, [x, y, 80, 16], sheet, from).when(on));
        }
        controls.push(cross(SIZE.0));
        window.art = art;
        window.refill(controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn places_and_conditions() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let (mut note, mut desktop) = (Note::default(), Desktop::default());
        let lairs = &tables.lore.lairs;
        let mut find = |note: &mut Note, control| {
            note.find(control, &mut desktop, (10_013_000, 7), &tables, &texts)
        };
        let rows = |deed| match deed {
            Some(Deed::Menu(_, rows)) => rows,
            other => panic!("{other:?}"),
        };
        // No area, no parts.
        assert_eq!(rows(find(&mut note, AREAS)).len(), 11);
        assert_eq!(rows(find(&mut note, AREAS + 1)).len(), 1);
        find(&mut note, OWN_MAP);
        assert_eq!(note.typed.map, Some(10_013_000));
        assert!(rows(find(&mut note, MAPS)).contains(&(texts.map(10_013_000), 10_013_000)));
        find(&mut note, SAVE);

        let count = |note: &Note| note.typed.run(lairs, &tables).unwrap().len();
        let one = count(&note);
        note.place(MAPS, 0, lairs);
        let part = count(&note);
        note.place(AREAS + 1, 0, lairs);
        let area = count(&note);
        note.place(AREAS, 0, lairs);
        assert!(one < part && part < area && area < count(&note));
        // Another area has other parts.
        note.place(AREAS, 10_013_000, lairs);
        assert!(note.typed.part.is_empty() && note.typed.map.is_none());

        find(&mut note, BACK);
        assert_eq!(note.typed, note.saved);
        find(&mut note, RESET);
        assert!(note.typed != note.saved && note.typed == Search::default());
        // What is being written comes first.
        note.memo.editing = true;
        assert!(matches!(find(&mut note, SEARCH), Some(Deed::Message(_))));
        note.memo.editing = false;
        find(&mut note, OWN_LEVEL);
        assert!(find(&mut note, SEARCH).is_none());
        assert_eq!(note.used.levels, [2, 12]);
    }
}
