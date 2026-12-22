//! What another player wears.
//!
//! From eco.exe: `0x664ca0`, `0x666ee0` and `0x8175b0`.

use crate::bag::Bag;
use crate::info::Texts;
use crate::stock::Shelf;
use crate::ui::{Desktop, Kind, Sprite, Window};
use eco_protocol::item::Item;
use eco_protocol::social::Social;

/// Not a number of the client.
pub const LOOK: u16 = 0x27A;

/// Who is looked at, and what that one wears.
#[derive(Default)]
pub struct Worn {
    pub whom: String,
    bag: Bag,
}

/// The name of the text that says why there is nothing to see, or other news.
pub type Heard = Result<Option<&'static str>, Social>;

impl Worn {
    pub fn hear(&mut self, news: Social, desktop: &mut Desktop, texts: &Texts) -> Heard {
        match news {
            // TODO: a DEM (1) shows without the six places for its parts, add them with 0x0266.
            Social::Worn(0 | 1) => self.bag = Bag::default(),
            Social::Worn(result) => {
                desktop.close(LOOK);
                return Ok(Some(match result {
                    -1 => "GAME_CHARAEQUIPINFO_ERR-1",
                    _ => "GAME_CHARAEQUIPINFO_ERR-2",
                }));
            }
            Social::WornBy(name) => {
                let title = texts.get("GAME_CHARAEQUIPINFO_TITLE").replace("%s", &name);
                self.whom = name;
                let (width, height) = desktop.size;
                desktop.open(Window {
                    id: LOOK,
                    at: ((width - 198) / 2, (height - 298) / 2),
                    size: (198, 298),
                    title: Some(title),
                    disabled: true,
                    ..Default::default()
                });
            }
            Social::WornItem(item) => self.bag.items.push(*item),
            Social::WornEnd => {
                if let Some(window) = desktop.window(LOOK) {
                    window.disabled = false;
                }
            }
            other => return Err(other),
        }
        Ok(None)
    }

    pub fn item(&self, id: u32) -> Option<&Item> {
        self.bag.get(id)
    }

    pub fn prepare(&self, desktop: &mut Desktop, shelf: &mut Shelf) {
        let Some(window) = desktop.window(LOOK) else {
            return;
        };
        let (tables, texts, loader) = (shelf.tables, shelf.texts, shelf.loader);
        shelf
            .stock
            .equipment(&self.bag, window, tables, texts, loader);
        // The same places, a little to the right and of another colour.
        for control in &mut window.controls {
            if let Kind::Slot(slot) = &mut control.kind {
                // It can only be looked at.
                slot.button = true;
                control.rect[0] += 25;
                control.rect[2] += 25;
                if let Some(Sprite(_, [u, ..])) = &mut slot.frame {
                    *u += 36;
                }
            }
        }
    }
}
