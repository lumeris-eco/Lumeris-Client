//! What missions, navigation, gifts, advertisements and walking on its own have in common: their tables, and what they want done.

use crate::defence::Orders;
use crate::missions::Ledger;
use crate::navi::Guide;
use crate::note::Lairs;
use crate::roads::Roads;
use crate::ui::{Art, Control, Desktop, Kind, Sheet, Slot, Sprite, Window};
use eco_assets::archive::Archive;
use std::io::Result;
use std::path::Path;

/// The tables.
#[derive(Default)]
pub struct Lore {
    pub missions: Ledger,
    pub guide: Guide,
    pub roads: Roads,
    pub lairs: Lairs,
    pub orders: Orders,
}

impl Lore {
    pub fn open(data: &Path) -> Result<Self> {
        let mut archive = Archive::open(&data.join("xls/table"))?;
        Ok(Self {
            missions: Ledger::open(&mut archive)?,
            guide: Guide::open(&mut archive)?,
            roads: Roads::open(&mut archive)?,
            lairs: Lairs::open(&mut archive)?,
            orders: Orders::open(&mut archive)?,
        })
    }
}

/// Where somebody wants to go: a map, and there an NPC or a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Goal {
    pub map: u32,
    pub npc: Option<u32>,
    pub cell: Option<(i32, i32)>,
}

/// Texts are named by their keys.
#[derive(Debug, PartialEq, Eq)]
pub enum Deed {
    Send(Vec<u8>),
    /// A line in the chat window.
    Line(&'static str),
    /// A box.
    Message(&'static str),
    /// A box, and what stands for `%s` in it.
    Told(&'static str, String),
    /// A box with a choice; its window has this number. And what stands for `%s`.
    Ask(u16, &'static str, String),
    /// Opens the window to whisper to somebody.
    Whisper(String),
    /// Asks somebody to be the master or the pupil.
    Bond(u32),
    /// Somebody wants to join the party.
    LetIn(u32, String),
    /// Rows to choose from, which come back with this number.
    Menu(u16, Vec<(String, u32)>),
    /// Opens the map of the world.
    World,
    Walk(Goal),
    /// Looks for the way to a map, and asks whether to go if it was not chosen in the window for that.
    Route(u32, bool),
    /// Goes the way that was found.
    Go,
}

/// A place that can be clicked but shows nothing itself, like a row of a list.
pub fn spot(id: u16, rect: [i32; 4], tip: String) -> Control {
    let slot = Slot {
        button: true,
        tip,
        ..Default::default()
    };
    Control {
        id,
        rect,
        kind: Kind::Slot(slot),
    }
}

/// The head of a column, 19 high, and what is in the middle of it (`0x6ed610`).
pub fn head(art: &mut Vec<Art>, [left, top, right, _]: [i32; 4], label: Option<Sprite>) {
    let part = |u, w| Sprite(Sheet::Buttons, [u, 0, w, 19]);
    art.push(Art::Sprite(part(224, 6), (left, top)));
    art.push(Art::Stretch(
        part(230, 6),
        [left + 6, top, right - 20, top + 19],
    ));
    art.push(Art::Sprite(part(236, 20), (right - 20, top)));
    art.extend(label.map(|label| {
        let Sprite(_, [_, _, w, h]) = label;
        Art::Sprite(label, ((left + right - w) / 2, top + (18 - h) / 2))
    }));
}

/// Window number, size, title and badge of a window; it starts in the middle.
pub fn frame(
    desktop: &Desktop,
    id: u16,
    size: (i32, i32),
    title: &str,
    badge: Option<(i32, i32)>,
) -> Window {
    Window {
        id,
        at: ((desktop.size.0 - size.0) / 2, (desktop.size.1 - size.1) / 2),
        size,
        title: Some(title.to_owned()),
        icon: badge.is_some(),
        badge,
        ..Default::default()
    }
}
