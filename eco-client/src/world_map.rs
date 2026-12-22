//! The map of the world, and what the small map shows besides the player.
//!
//! From eco.exe: window `0x787520`, `0x78cb20` and `0x78d8b0`, place of a map `0x78bd70`, other number of a map `0x8a7c70` and `0x8a8d60`, targets of
//! the quest `0x78aad0`, tips `0x7864c0` and `0x78eef0`, halves of a place `0x78b610`, marks of a map `0x790a30` and `0x78a8a0`.

use crate::actor::Loader;
use crate::hud::Mark;
use crate::info::Texts;
use crate::look::{Tables, cell, number};
use crate::ui::{Art, CLOSE, Control, Desktop, Kind, Painter, Sheet, Slot, Sprite, Window};
use eco_assets::archive::Archive;
use eco_assets::map::Map;
use eco_assets::table::parse_table;
use eco_assets::tex::Texture;
use eco_protocol::quest::{DONE, FAILED, NONE, Quest, Task};
use eco_render::ui::TextureId;
use std::collections::HashMap;
use std::io::Result;
use std::path::Path;

pub const WORLD: u16 = 0x24E;
/// One for each world: Emil, Titania and Dominion.
const TABS: [u16; 3] = [0xB94, 0xB95, 0xB96];
const CELLS: u16 = 0x100;

/// Side of a place.
const SIDE: i32 = 44;
const SUBJUGATE: u32 = 1;
const TRANSPORT: u32 = 4;
/// How long found monsters stay.
const FOUND_SECONDS: f32 = 3600.0;

/// The tables.
#[derive(Default)]
pub struct Atlas {
    /// Where a map is, by its number, its world and whether it lies under another. And the number that shows it instead.
    places: HashMap<(u32, u32, u32), (i32, i32, u32)>,
    /// The map in whose place another one is.
    others: HashMap<u32, u32>,
}

impl Atlas {
    pub fn open(data: &Path) -> Result<Self> {
        let mut archive = Archive::open(&data.join("xls/table"))?;
        let mut table = |name: &str| {
            let bytes = archive.read(name)?.unwrap_or_default();
            Ok::<_, std::io::Error>(parse_table(&bytes))
        };
        let mut places = HashMap::new();
        for r in table("worldmap_info.csv")? {
            let [x, y] = [3, 4].map(|i| cell(&r, i).parse().unwrap_or(0));
            let key = (number(&r, 0), number(&r, 1), number(&r, 2));
            places.entry(key).or_insert((x, y, number(&r, 5)));
        }
        let mut others = HashMap::new();
        for r in table("mapname.csv")? {
            others.entry(number(&r, 0)).or_insert(number(&r, 5));
        }
        Ok(Self { places, others })
    }

    /// The number that the map of the world knows a map by.
    fn known(&self, map: u32) -> u32 {
        let other = self.others.get(&map).filter(|&&n| n > 0);
        *other.unwrap_or(&map)
    }

    fn place(&self, map: u32, world: u32) -> Option<(i32, i32)> {
        let number = map / 1000 % 1000;
        if map / 1_000_000 != 10 + world {
            return None;
        }
        let (mut x, mut y, link) = *self.places.get(&(number, world, 0))?;
        if link > 0 && link == map % 1000 {
            (x, y, _) = *self.places.get(&(number * 1000 + link, world, 1))?;
        }
        Some((x, y))
    }
}

/// The maps that matter to a quest, by the numbers they are known by.
fn targets(task: &Task, tables: &Tables) -> Vec<u32> {
    let home = |i: usize| {
        let npc = tables.npcs.iter().find(|n| n.id == task.npcs[i]);
        npc.map(|n| n.map)
    };
    let kind = tables.quests.kind(task.id);
    let maps: Vec<u32> = match (task.state, kind) {
        (NONE, _) => Vec::new(),
        (DONE | FAILED, SUBJUGATE | TRANSPORT) => home(0).into_iter().collect(),
        (DONE | FAILED, _) => Vec::new(),
        (_, SUBJUGATE) => task.maps.iter().copied().filter(|&m| m != 0).collect(),
        (_, TRANSPORT) => [home(1), home(2)].into_iter().flatten().collect(),
        _ => Vec::new(),
    };
    let mut known: Vec<u32> = maps.iter().map(|&m| tables.atlas.known(m)).collect();
    known.dedup();
    known
}

/// What the tip of a place says about the quest.
fn about(task: &Task, map: u32, tables: &Tables, texts: &Texts) -> String {
    let title = |key| format!("\n{}", texts.get(&format!("GAME_WORLDMAP_QUESTINFO_{key}")));
    let space = texts.get("GAME_WORLDMAP_QUESTINFO_SPACE");
    let here = |m: u32| tables.atlas.known(m) / 1000 == map / 1000;
    let mut text = String::new();
    let person = |i: usize, key| {
        let npc = tables.npcs.iter().find(|n| n.id == task.npcs[i]);
        let npc = npc.filter(|n| here(n.map));
        npc.map_or(String::new(), |n| {
            let place = texts.map(n.map);
            format!("{}\n{space}{place}\n{space}{}", title(key), n.name)
        })
    };
    match (task.state, tables.quests.kind(task.id)) {
        (DONE | FAILED, SUBJUGATE | TRANSPORT) => text += &person(0, "CLIENT"),
        (NONE | DONE | FAILED, _) => {}
        (_, TRANSPORT) => text = person(1, "SENDER") + &person(2, "RECEIVER"),
        (_, SUBJUGATE) => {
            let maps = task.maps.iter().filter(|&&m| m != 0 && here(m));
            let maps: Vec<u32> = maps.copied().collect();
            let mut list = |key, names: Vec<String>| {
                if !names.is_empty() {
                    text += &title(key);
                }
                for name in names {
                    text += &format!("\n{space}{name}");
                }
            };
            let floors = maps.iter().filter(|&&m| m != map);
            list("TARGETMAP", floors.map(|&m| texts.map(m)).collect());
            if !maps.is_empty() {
                let monsters = task.things.iter().filter_map(|m| tables.monsters.get(m));
                list("TARGETMONSTER", monsters.map(|m| m.name.clone()).collect());
            }
        }
        _ => {}
    }
    text
}

/// Whether stepping there leads somewhere.
fn is_gate(event: i32) -> bool {
    matches!(event, 10_000_000..=10_999_999 | 90_000_729 | 90_000_731)
}

/// The first cell of every way out.
fn gates(map: &Map) -> Vec<(i32, i32)> {
    let mut seen = Vec::new();
    let mut gates = Vec::new();
    for y in 0..map.height {
        for x in 0..map.width {
            let event = map.cell((x, y)).map_or(0, |c| c.event);
            if is_gate(event) && !seen.contains(&event) {
                seen.push(event);
                gates.push((x, y));
            }
        }
    }
    gates
}

/// What the player is at, for the arrow.
pub struct Here {
    pub map: u32,
    pub cell: (i32, i32),
    pub degrees: i32,
}

#[derive(Default)]
pub struct WorldMap {
    /// Whose picture is there or on its way.
    world: Option<u32>,
    fresh: Option<Texture>,
    picture: Option<TextureId>,
    /// Of the light on the targets.
    time: f32,
    /// Of the map that the player is in.
    gates: Vec<(i32, i32)>,
    monsters: Vec<(i32, i32)>,
    monster_seconds: f32,
    bosses: Vec<(i32, i32)>,
    leader: Option<(i32, i32)>,
}

impl WorldMap {
    /// Another map: what was found in the last one is gone.
    pub fn enter(&mut self, map: &Map) {
        self.gates = gates(map);
        self.monsters.clear();
        self.bosses.clear();
        self.leader = None;
    }

    /// Gives the name of a text to show, if there is one. The original has it in a box, here it is a line.
    pub fn hear(&mut self, news: Quest) -> Option<&'static str> {
        let wide = |(x, y): (u8, u8)| (i32::from(x), i32::from(y));
        match news {
            Quest::Marks { bosses, cells } => {
                let none = cells.is_empty();
                let cells = cells.into_iter().map(wide).collect();
                if bosses {
                    self.bosses = cells;
                    // TODO: an empty list and the order to clear it are the same here, so nothing is said.
                    return None;
                }
                (self.monsters, self.monster_seconds) = (cells, FOUND_SECONDS);
                none.then_some("GAME_MOBSEARCH_ERR_NOT")
            }
            Quest::Leader(cell) => {
                self.leader = cell.map(wide);
                None
            }
            // TODO: a flash and the windows of missions are not here, add them with the effects and those windows.
            _ => None,
        }
    }

    pub fn update(&mut self, dt: f32) {
        self.time += dt;
        self.monster_seconds -= dt;
        if self.monster_seconds < 0.0 {
            self.monsters.clear();
        }
    }

    pub fn loaded(&mut self, world: u32, picture: Option<Texture>) {
        if self.world == Some(world) {
            self.fresh = picture;
        }
    }

    /// `0x78d4d0`: below the arrow of the player the party and the ways out, above it what was searched for. `party`: place in the
    /// party, name and cell.
    pub fn marks(
        &self,
        map: u32,
        party: impl Iterator<Item = (i32, String, (i32, i32))>,
        tables: &Tables,
    ) -> [Vec<Mark>; 2] {
        let at = |cell: &(i32, i32), sprite: [i32; 4]| Mark {
            sprite: Sprite(Sheet::Frames, sprite),
            cell: *cell,
            tip: String::new(),
        };
        let party = party.filter(|(i, ..)| (0..8).contains(i));
        let mut below: Vec<Mark> = party
            .map(|(i, tip, cell)| Mark {
                tip,
                ..at(&cell, [24 * i, 229, 24, 24])
            })
            .collect();
        below.extend(self.gates.iter().map(|c| at(c, [240, 168, 10, 10])));
        // The original walks over the cells for them; that all of the table stand on theirs is a guess.
        let npcs = tables.npcs.iter().filter(|n| n.map == map && n.shown);
        let npcs = npcs.filter(|n| !(12_000_000..=12_999_999).contains(&n.id));
        below.extend(npcs.map(|n| Mark {
            tip: n.name.clone(),
            ..at(&n.cell, [248, 0, 4, 4])
        }));
        let monsters = self.monsters.iter().map(|c| at(c, [248, 22, 5, 5]));
        let bosses = self.bosses.iter().map(|c| at(c, [248, 15, 7, 7]));
        let mut above: Vec<Mark> = monsters.chain(bosses).collect();
        above.extend(self.leader.map(|cell| Mark {
            sprite: Sprite(Sheet::Part20, [130, 176, 26, 12]),
            cell,
            tip: String::new(),
        }));
        [below, above]
    }

    /// `has_picture`: of the small map. Without one, and in other kinds of maps, nothing happens.
    pub fn toggle(&mut self, map: u32, has_picture: bool, desktop: &mut Desktop, texts: &Texts) {
        // TODO: dungeons and maps with 6 and 8 in front have maps of their own, add them with `0x7893b0` and `0x787d60`.
        if desktop.window(WORLD).is_some() {
            return desktop.close(WORLD);
        }
        let world = (map / 1_000_000).wrapping_sub(10);
        if !has_picture || world > 2 {
            return;
        }
        let mut controls = vec![crate::stock::cross(530)];
        for (i, id) in TABS.into_iter().enumerate() {
            let x = 80 * i as i32;
            controls.push(Control {
                id,
                rect: [x + 1, 20, x + 81, 36],
                kind: Kind::Tab {
                    sprite: Sprite(Sheet::Worlds, [x, 64, 80, 16]),
                    selected: i as u32 == world,
                },
            });
        }
        desktop.open(Window {
            id: WORLD,
            at: (150, 64),
            size: (530, 561),
            title: Some(texts.get("GAME_MINIMAP_WORLDMAP").to_owned()),
            controls,
            ..Default::default()
        });
    }

    pub fn prepare(
        &mut self,
        task: Option<&Task>,
        here: &Here,
        desktop: &mut Desktop,
        (tables, texts, loader): (&Tables, &Texts, &Loader),
        painter: &mut Painter,
    ) {
        if let Some(picture) = self.fresh.take() {
            match self.picture {
                Some(id) => painter.ui.replace(id, &picture),
                None => self.picture = Some(painter.ui.add(&picture)),
            }
        }
        let Some(window) = desktop.window(WORLD) else {
            return;
        };
        let chosen = |c: &Control| matches!(c.kind, Kind::Tab { selected: true, .. });
        let world = window.controls.iter().filter(|c| TABS.contains(&c.id));
        let world = world.clone().position(chosen).unwrap_or(0) as u32;
        let changed = self.world != Some(world);
        if changed {
            self.world = Some(world);
            loader.continent(world);
        }
        window.art.clear();
        if let Some(picture) = self.picture {
            let to = [5, 36, 525, 556];
            window
                .art
                .push(Art::Picture(picture, to, [0, 0, 520, 520], u32::MAX));
        }
        let atlas = &tables.atlas;
        if let Some(task) = task {
            // Up and down between 0.15 and 0.375.
            let step = self.time * 0.25 % 0.45;
            let alpha = 0.15 + if step > 0.225 { 0.45 - step } else { step };
            let color = ((alpha * 255.0) as u32) << 24 | 0xFF_0000;
            for map in targets(task, tables) {
                if let Some((x, y)) = atlas.place(map, world) {
                    let (x, y) = (x + 21, y + 52);
                    let to = [x, y, x + SIDE, y + SIDE];
                    window.art.push(Art::Fill(to, color));
                }
            }
        }
        if let Some((x, y)) = atlas.place(here.map, world) {
            let scale = match here.map {
                10_060_000 | 10_070_000 => 0.5,
                12_021_000..=12_021_999 => 0.681_818_2,
                _ => 1.0,
            };
            let part = |tile: i32| ((tile + 1) as f32 * scale * 0.171_821_3 + 0.5) as i32;
            let at = (
                x + 16 + part(here.cell.0) - 8,
                y + 36 + part(here.cell.1) + 3,
            );
            let turn = (here.degrees as f32).to_radians();
            let arrow = Sprite(Sheet::Frames, [0, 149, 26, 26]);
            window.art.push(Art::Turned(arrow, at, turn));
        }
        window
            .controls
            .retain(|c| c.id == CLOSE || TABS.contains(&c.id));
        let mut places: Vec<_> = atlas
            .places
            .iter()
            .filter(|((_, w, d), _)| (*w, *d) == (world, 0))
            .collect();
        places.sort_unstable_by_key(|(key, _)| **key);
        for ((number, ..), &(x, y, _)) in places {
            let (x, y) = (x + 21, y + 52);
            let base = (10 + world) * 1_000_000 + number * 1000;
            let whole = [x, y, x + SIDE, y + SIDE];
            let halves = match base {
                10_063_000 => vec![
                    (10_063_100, [x, y, x + 22, y + SIDE]),
                    (base, [x + 22, y, x + SIDE, y + SIDE]),
                ],
                10_019_000 => vec![(10_019_100, whole)],
                12_021_000 => vec![(base, [x - 5, y, x + 25, y + 30])],
                _ => vec![(base, whole)],
            };
            for (map, rect) in halves {
                let mut tip = texts.map(map);
                if tip.is_empty() {
                    continue;
                }
                if let Some(task) = task {
                    tip += &about(task, map, tables, texts);
                }
                window.controls.push(Control {
                    id: CELLS + window.controls.len() as u16,
                    rect,
                    // TODO: a click does nothing, let it walk there with the tables of the ways (`0x78ddf0`).
                    kind: Kind::Slot(Slot {
                        tip,
                        ..Default::default()
                    }),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_protocol::quest::RUNNING;

    #[test]
    fn places_of_maps() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let atlas = &tables.atlas;
        assert_eq!(atlas.place(10_001_000, 0), Some((264, 88)));
        assert_eq!(atlas.place(10_001_000, 1), None);
        assert_eq!(atlas.place(30_010_000, 0), None);
        assert_eq!(atlas.known(10_024_000), 10_023_000);
        // To kill Pururu in the eastern plains.
        let mut task = Task {
            id: 10_000_001,
            state: RUNNING,
            maps: [10_025_000, 0, 0],
            things: [10_000_000, 0, 0],
            ..Default::default()
        };
        assert_eq!(targets(&task, &tables), [10_025_000]);
        let tip = about(&task, 10_025_000, &tables, &texts);
        let monster = &tables.monsters[&10_000_000].name;
        assert_eq!(tip, format!("\nTarget Monster\n {monster}"));
        assert_eq!(about(&task, 10_001_000, &tables, &texts), "");
        (task.state, task.npcs) = (DONE, [11_000_001, 0, 0]);
        assert_eq!(targets(&task, &tables), [10_023_000]);
    }
}
