//! The list of monsters that an item can search for on the map.
//!
//! From eco.exe: `0x848310`, window `0x791ff0`, `0x7920d0` and `0x7924e0` with the places of `UI_MOBSEARCH_WND`, OK `0x792420`, its end `0x7923d0`.

use crate::event::link;
use crate::info::Texts;
use crate::look::Tables;
use crate::ui::{CANCEL, CLOSE, Control, Desktop, Kind, List, OK, Sheet, Window};
use eco_protocol::quest::{end_search, search};

pub const WINDOW: u16 = 0x2648;
const LIST: u16 = 0x2649;
const SIZE: (i32, i32) = (320, 218);

#[derive(Default)]
pub struct Search {
    ids: Vec<u32>,
    first: usize,
}

impl Search {
    pub fn open(&mut self, ids: Vec<u32>, desktop: &mut Desktop, tables: &Tables, texts: &Texts) {
        let name = |id| tables.monsters.get(id).map_or("unknown item", |m| &m.name);
        let rows: Vec<String> = ids.iter().map(|id| name(id).to_owned()).collect();
        (self.ids, self.first) = (ids, 0);
        let button = |id, x, u| Control::button(id, [x, 196, 56, 16], Sheet::Buttons, (u, 0));
        let bar = Kind::Scroll {
            rows: rows.len(),
            view: 10,
            first: 0,
        };
        let mut window = Window {
            id: WINDOW,
            at: ((desktop.size.0 - SIZE.0) / 2, (desktop.size.1 - SIZE.1) / 2),
            size: SIZE,
            title: Some(texts.get("GAME_MOBSEARCH_WND_TITLE").to_owned()),
            controls: vec![
                Control {
                    id: LIST,
                    rect: [4, 20, 296, 193],
                    kind: Kind::List(List {
                        plain: true,
                        ..List::new(rows, usize::MAX)
                    }),
                },
                Control {
                    id: 0,
                    rect: [300, 20, 316, 193],
                    kind: bar,
                },
                button(OK, 84, 0),
                button(CANCEL, 180, 56),
                Control::button(CLOSE, [SIZE.0 - 28, -13, 24, 24], Sheet::Title, (208, 28)),
            ],
            ..Default::default()
        };
        window.focus_on(LIST);
        desktop.open(window);
    }

    pub fn prepare(&mut self, desktop: &mut Desktop) {
        if let Some(window) = desktop.window(WINDOW) {
            link(window, &mut self.first);
        }
    }

    /// What to send. The server is told of the end of the search however the window closes.
    pub fn command(&mut self, control: u16, desktop: &mut Desktop) -> Vec<Vec<u8>> {
        let list = desktop.window(WINDOW).and_then(|w| w.control(LIST));
        let chosen = match list.map(|c| &c.kind) {
            Some(Kind::List(list)) => self.ids.get(list.selected),
            _ => None,
        };
        let mut packets = Vec::new();
        if control == OK {
            let Some(&id) = chosen else {
                return packets;
            };
            packets.push(search(id));
        }
        desktop.close(WINDOW);
        packets.push(end_search());
        packets
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn one_is_chosen_and_the_search_ends() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let (mut all, mut desktop) = (Search::default(), Desktop::default());
        desktop.resize((1024, 768));
        all.open(vec![10_010_100, 1], &mut desktop, &tables, &texts);
        assert!(all.command(OK, &mut desktop).is_empty());
        let Some(Kind::List(list)) = desktop
            .window(WINDOW)
            .and_then(|w| w.control(LIST))
            .map(|c| &mut c.kind)
        else {
            panic!("no list");
        };
        let name = tables.monsters[&10_010_100].name.clone();
        assert_eq!(list.rows, [name, "unknown item".to_owned()]);
        list.selected = 0;
        let sent = all.command(OK, &mut desktop);
        assert_eq!(sent, [search(10_010_100), end_search()]);
        assert!(desktop.window(WINDOW).is_none());
        all.open(vec![1], &mut desktop, &tables, &texts);
        assert_eq!(all.command(CANCEL, &mut desktop), [end_search()]);
    }
}
