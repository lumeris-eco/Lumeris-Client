//! What another player wears.
//!
//! From eco.exe: `0x664ca0`, `0x666ee0`, `0x667190` and `0x8175b0`.

use crate::bag::{Bag, PARTS};
use crate::info::Texts;
use crate::machine;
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
    dem: bool,
}

/// The name of the text that says why there is nothing to see, or other news.
pub type Heard = Result<Option<&'static str>, Social>;

impl Worn {
    pub fn hear(&mut self, news: Social, desktop: &mut Desktop, texts: &Texts) -> Heard {
        match news {
            Social::Worn(result @ (0 | 1)) => (self.bag, self.dem) = (Bag::default(), result == 1),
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
                let w = if self.dem { 259 } else { 198 };
                desktop.open(Window {
                    id: LOOK,
                    at: ((width - w) / 2, (height - 298) / 2),
                    size: (w, 298),
                    title: Some(title),
                    disabled: true,
                    ..Default::default()
                });
            }
            Social::WornItem(item) => self.bag.items.push(*item),
            Social::WornPart(mut item) => {
                // Apart from the clothes, also by number (`0x8219f0`).
                item.id = item.id.wrapping_add(800_000_000);
                item.place = item.place.saturating_add(PARTS);
                self.bag.items.push(*item);
            }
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
        // The same places, a little to one side and of another colour.
        let aside = if self.dem { -10 } else { 25 };
        for control in &mut window.controls {
            if let Kind::Slot(slot) = &mut control.kind {
                control.rect[0] += aside;
                control.rect[2] += aside;
                if let Some(Sprite(_, [u, ..])) = &mut slot.frame {
                    *u += 36;
                }
            }
        }
        if self.dem {
            machine::parts(window, &self.bag, machine::OTHERS, 0, shelf);
        }
        for control in &mut window.controls {
            if let Kind::Slot(slot) = &mut control.kind {
                // It can only be looked at.
                slot.button = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Tables;
    use crate::stock::as_new;
    use std::path::Path;

    #[test]
    fn a_dem_shows_its_parts_apart_from_its_clothes() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let mut desktop = Desktop::default();
        let mut worn = Worn::default();
        let mut hear = |news| assert_eq!(worn.hear(news, &mut desktop, &texts), Ok(None));
        let thing = |place| {
            let item = as_new(81_001_800, &tables);
            Box::new(Item {
                id: 7,
                place,
                ..item
            })
        };
        hear(Social::Worn(1));
        hear(Social::WornBy("Bea".into()));
        hear(Social::WornItem(thing(11)));
        hear(Social::WornPart(thing(11)));
        assert_eq!(desktop.window(LOOK).unwrap().size.0, 259);
        assert_eq!(worn.item(7).unwrap().place, 11);
        assert_eq!(worn.item(800_000_007).unwrap().place, PARTS + 11);
    }
}
