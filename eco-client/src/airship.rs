//! What a flying garden is made of: the airship around its deck, and the room in its house.
//!
//! From eco.exe: building `0x8a0550`, default parts `0x8a09b0`, parts of items `0x8aabf0`, colours `0x89ffa0`, motions `0x8a0090`,
//! drawing `0x8a3d60`.

use crate::character::{Character, Wardrobe};
use crate::look::Tables;
use crate::solid::Solid;
use eco_render::{Drawable, Renderer};
use glam::Mat4;

/// The place for sails, and the kind of item that is one large sail instead of six.
const SAILS: usize = 1;
const FLYING_SAIL: u8 = 0x22;
const STANDS: &str = "111";
const FLIES: &str = "121";
/// What the sail that was put on just now sounds like.
pub const HOISTED: u32 = 2231;

/// Item and colour of each part, by its place.
pub type Parts = [(u32, u8); 8];

/// The outside, and the inside of the house.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Deck,
    Room,
}

impl Side {
    pub fn of(map: u32) -> Option<Self> {
        match map / 1_000_000 {
            70 => Some(Self::Deck),
            75 => Some(Self::Room),
            _ => None,
        }
    }
}

/// Number of a model and its file, without the ending. They are drawn in this order, the floors last.
fn files(parts: &Parts, side: Side, tables: &Tables) -> Vec<(usize, String)> {
    let file = |place: usize, usual: &str| {
        let (item, color) = parts[place];
        let known = tables.more.furniture.get(&item);
        let own = known.and_then(|row| tables.creature(row.pict));
        let mut name = own.map_or_else(|| usual.to_owned(), |own| own.body[0].clone());
        // One large sail keeps its colour.
        if let Some(at) = name
            .rfind('_')
            .filter(|_| place != SAILS || !single(parts, tables))
        {
            name.replace_range(at + 1.., &format!("{color:02}"));
        }
        name
    };
    let mut all = match side {
        Side::Deck => {
            let sails = if single(parts, tables) { 1 } else { 6 };
            let mut all = vec![(0, file(0, "5002_01_00_00"))];
            all.extend((1..=sails).map(|i| (i, file(SAILS, "5003_00_00_00"))));
            all.push((8, file(3, "")));
            all.push((7, file(2, "5001_00_50_00")));
            all
        }
        Side::Room => vec![
            (12, file(7, "5004_00_09_00")),
            (11, file(6, "5005_01_09_00")),
        ],
    };
    all.retain(|(_, name)| !name.is_empty());
    all
}

fn single(parts: &Parts, tables: &Tables) -> bool {
    let sail = tables.items.get(&parts[SAILS].0);
    sail.is_some_and(|item| item.class == FLYING_SAIL)
}

/// Loads what it is made of. What cannot be loaded is left out.
pub fn load(wardrobe: &mut Wardrobe, parts: &Parts, side: Side) -> Vec<(usize, Character)> {
    let tables = wardrobe.tables.clone();
    let mut models = Vec::new();
    for (number, name) in files(parts, side, &tables) {
        let clips: String = name
            .splitn(3, '_')
            .take(2)
            .map(|n| format!("{n}_"))
            .collect();
        match wardrobe.model(&format!("{name}.txt"), 0, &[STANDS, FLIES], &clips) {
            Ok(model) => models.push((number, model)),
            Err(e) => eprintln!("Bagian taman {name} dilewati: {e}"),
        }
    }
    models
}

#[derive(Default)]
pub struct Ship {
    pub parts: Parts,
    /// The number of the last order, until it is here.
    pub ordered: Option<u32>,
    models: Vec<(usize, Character, Vec<Drawable>)>,
}

impl Ship {
    pub fn arrive(&mut self, ticket: u32, models: Vec<(usize, Character)>, renderer: &Renderer) {
        if self.ordered.take_if(|ordered| *ordered == ticket).is_none() {
            return;
        }
        let models = models.into_iter().map(|(number, mut model)| {
            model.play(STANDS, 0.0);
            let drawables = model.upload(renderer);
            (number, model, drawables)
        });
        self.models = models.collect();
    }

    /// Whether the sail in place `place` is one large one.
    pub fn hoists(&self, place: u32, tables: &Tables) -> bool {
        place as usize == SAILS && single(&self.parts, tables)
    }

    pub fn fly(&mut self) {
        let sail = self.models.iter_mut().find(|(number, ..)| *number == SAILS);
        if let Some((_, sail, _)) = sail {
            sail.play(FLIES, 0.0);
        }
    }

    pub fn update(&mut self, dt: f32) {
        for (_, model, _) in &mut self.models {
            model.advance(dt);
        }
    }

    /// Six sails and the house hang on the body.
    fn root(&self, number: usize) -> Mat4 {
        let bone = match number {
            1..=6 if self.models.iter().any(|(n, ..)| *n == 6) => {
                format!("ssail_{:02}", number - 1)
            }
            8 => "center_00".to_owned(),
            _ => return Mat4::IDENTITY,
        };
        let body = self.models.iter().find(|(n, ..)| *n == 0);
        let place = body.and_then(|(_, body, _)| body.bone(Mat4::IDENTITY, bone.as_bytes()));
        place.unwrap_or(Mat4::IDENTITY)
    }

    pub fn place(&self, renderer: &Renderer) -> impl Iterator<Item = &Drawable> {
        for (number, model, drawables) in &self.models {
            model.place(renderer, drawables, self.root(*number), 1.0);
        }
        self.models.iter().flat_map(|(_, _, drawables)| drawables)
    }

    /// What nobody walks through: the house and the edge of the deck, or the walls of the room (`0x53b2a0`).
    pub fn solids(&self) -> Vec<Solid> {
        self.boxes(&[8, 7, 12])
    }

    /// Where no furniture goes into: the house, or the walls of the room (`0x8a80b0`).
    pub fn walls(&self) -> Vec<Solid> {
        self.boxes(&[8, 12])
    }

    fn boxes(&self, models: &[usize]) -> Vec<Solid> {
        let mut all = Vec::new();
        for wanted in models {
            for (number, model, _) in self.models.iter().filter(|(n, ..)| n == wanted) {
                let root = self.root(*number);
                all.extend(model.boxes.iter().map(|b| Solid::new(b, root)));
            }
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn parts_become_models() {
        let mut wardrobe = Wardrobe::open(Path::new("../../data")).unwrap();
        let mut parts = Parts::default();
        for (side, count) in [(Side::Deck, 8), (Side::Room, 2)] {
            let models = load(&mut wardrobe, &parts, side);
            assert_eq!(models.len(), count);
            assert!(models.iter().all(|(_, m)| m.pieces().next().is_some()));
            if let Some((_, body)) = models.iter().find(|(n, _)| *n == 0) {
                for bone in ["ssail_00", "ssail_05", "center_00"] {
                    assert!(
                        body.bone(Mat4::IDENTITY, bone.as_bytes()).is_some(),
                        "{bone}"
                    );
                }
            }
        }
        // One large sail and a house.
        let sail = |t: &Tables| {
            t.items
                .iter()
                .find(|(_, i)| i.class == FLYING_SAIL)
                .map(|(n, _)| *n)
        };
        let house = |t: &Tables| {
            t.items
                .iter()
                .find(|(_, i)| i.class == 0x1C)
                .map(|(n, _)| *n)
        };
        parts[1].0 = sail(&wardrobe.tables).unwrap();
        parts[3].0 = house(&wardrobe.tables).unwrap();
        let mut numbers: Vec<_> = load(&mut wardrobe, &parts, Side::Deck)
            .iter()
            .map(|m| m.0)
            .collect();
        numbers.sort_unstable();
        assert_eq!(numbers, [0, 1, 7, 8]);
        parts[2] = (0, 3);
        let files = files(&parts, Side::Deck, &wardrobe.tables);
        assert_eq!(files.last().unwrap().1, "5001_00_50_03");
    }

    #[test]
    fn every_part_can_be_loaded() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        // Kinds of items by the place they go to.
        for (class, place) in [
            (0x19, 2),
            (0x1B, 1),
            (0x22, 1),
            (0x1C, 3),
            (0x20, 6),
            (0x21, 7),
        ] {
            let side = if place > 5 { Side::Room } else { Side::Deck };
            let usual = if place == 3 { 9 } else { 8 };
            for (&item, _) in tables.items.iter().filter(|(_, i)| i.class == class) {
                let mut parts = Parts::default();
                parts[place].0 = item;
                let wanted = match (side, class) {
                    (Side::Room, _) => 2,
                    (_, 0x22) => 3,
                    _ => usual,
                };
                assert_eq!(files(&parts, side, &tables).len(), wanted, "{item}");
            }
        }
    }
}
