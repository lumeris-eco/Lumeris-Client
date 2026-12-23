//! The Traveler's Note: all monsters, what is known about them, and where they live.
//!
//! From eco.exe: window `0x7963e0`, commands `0x798ed0`, the search `0x79d370`, `0x79b180`, `0x79bfc0` and `0x79acb0`, what shows `0x79e370`,
//! those of a map `0x79acb0`, keys in the list `0x79a4b0`, monsters `0x960470`, the right side `0x79d690`, the rows `0x79abd0`, places on the map of the world `0x786c80` and `0x789c80`, news `0x86cd80`, `0x86cdc0` and
//! `0x86ce20`.

mod finder;
mod memo;
mod sight;

use crate::actor::{Body, Loader};
use crate::figure::Figure;
use crate::info::Texts;
use crate::journey::{Deed, frame, spot};
use crate::look::{Tables, cell, number};
use crate::quests::fill;
use crate::stock::cross;
use crate::text::{BROWN, DARK_BROWN, Text};
use crate::ui::{
    Art, At, CLOSE, Command, Control, Desktop, Font, Input, Kind, OK, Painter, Sheet, Sprite,
    Window, text,
};
use crate::world_map::WORLD;
use eco_assets::archive::Archive;
use eco_assets::map::Map;
use eco_assets::table::parse_table;
use eco_protocol::journey::Journey;
use eco_render::Renderer;
use memo::Memo;
use sight::Sight;
use std::collections::{BTreeSet, HashMap};
use std::io::Result;
use std::path::PathBuf;
use winit::keyboard::NamedKey;

pub const WINDOW: u16 = 0x283C;
/// The menu of types.
pub const TYPES: u16 = 0x283D;
pub const WINDOWS: [u16; 2] = [WINDOW, finder::FINDER];
pub const MENUS: [u16; 4] = [TYPES, finder::AREAS, finder::AREAS + 1, finder::MAPS];

const TABS: u16 = 0x100;
const LOW: u16 = 0x283E;
const HIGH: u16 = 0x283F;
const NAME: u16 = 0x2840;
const ITEM: u16 = 0x2841;
const PAGE: u16 = 0x2842;
const TYPE: u16 = 0x2843;
const OWN_LEVEL: u16 = 0x2844;
const ELEMENTS: u16 = 0x2845;
const OWN_MAP: u16 = 0x284C;
const SEARCH: u16 = 0x284D;
const RESET: u16 = 0x284E;
/// Searches with what was chosen on all pages.
const FILTER: u16 = 0x284F;
const PAGES: u16 = 0x2852;
const LIVE_MAP: u16 = 0x2856;
/// All, normal and material ones.
const SORTS: u16 = 0x2884;
const ROWS: u16 = 0x110;
const VIEW: usize = 32;
const STEP: i32 = 14;

const WHITE: u32 = 0xFFFF_FFFF;
const BLUE: u32 = 0xFF00_99FF;
const GREEN: u32 = 0xFF00_7E00;
const EDITING: u32 = 0xFFFF_0033;
/// Types of monsters as the texts number them. The last ones: none of these, and bosses of any type.
const KINDS: [(&str, u32); 12] = [
    ("PLANT", 1),
    ("BIRD", 2),
    ("ANIMAL", 3),
    ("INSECT", 4),
    ("WATER_ANIMAL", 5),
    ("MAGIC_CREATURE", 6),
    ("UNDEAD", 7),
    ("MACHINE", 8),
    ("HUMAN", 9),
    ("ELEMENT", 10),
    ("ROCK", 11),
    ("TREE", 12),
];
const OTHER: u32 = 13;
const BOSS: u32 = 14;

struct Beast {
    id: u32,
    name: String,
    level: u32,
    kind: u32,
    material: bool,
    boss: bool,
    /// Looks like the player.
    mirror: bool,
    /// Its rare items are for everybody.
    open: bool,
    /// The strongest of seven, none first.
    element: usize,
    experience: String,
    job_experience: String,
    /// 0 is an item that nobody knows.
    items: Vec<u32>,
    rare: Vec<u32>,
    always_known: bool,
    /// Its number in the notes.
    number: u32,
}

/// The tables.
#[derive(Default)]
pub struct Lairs {
    /// Material ones first, each part by level.
    beasts: Vec<Beast>,
    homes: HashMap<u32, BTreeSet<u32>>,
    /// Two names of the area of a map, and whether nothing is told about where its monsters live.
    areas: HashMap<u32, (String, String, bool)>,
    /// Those maps as they are in the table.
    order: Vec<u32>,
}

impl Lairs {
    pub fn open(archive: &mut Archive) -> Result<Self> {
        let mut table = |name: &str| {
            let bytes = archive.read(name)?.unwrap_or_default();
            Ok::<_, std::io::Error>(parse_table(&bytes))
        };
        let beasts = table("monster.csv")?;
        let beasts = beasts.iter().filter(|r| number(r, 122) > 0).map(|r| {
            let marks = cell(r, 3);
            let kind = KINDS.iter().find(|(word, _)| marks.starts_with(word));
            let items = |columns: &[usize]| {
                let mut items = Vec::new();
                for &i in columns {
                    let word = cell(r, i);
                    if !matches!(word, "" | "0" | "null") {
                        let id = word.trim_start_matches(['P', 'p', '_']);
                        let id = id.parse().unwrap_or(0);
                        if !items.contains(&id) {
                            items.push(id);
                        }
                    }
                }
                items
            };
            // The first of equal ones.
            let element = (0..7).rev().max_by_key(|i| number(r, 47 + i));
            Beast {
                id: number(r, 0),
                name: cell(r, 1).to_owned(),
                level: number(r, 10),
                kind: kind.map_or(OTHER, |(_, kind)| *kind),
                material: marks.contains("_MATERIAL"),
                boss: marks.contains("_BOSS") || marks.contains("_SPBOSS"),
                mirror: marks.contains("_MIRROR"),
                open: marks.contains("_INFO"),
                element: element.unwrap_or(0),
                experience: cell(r, 108).to_owned(),
                job_experience: cell(r, 109).to_owned(),
                items: items(&[113, 114, 115, 116, 117, 120]),
                rare: items(&[118, 119]),
                always_known: number(r, 122) == 2,
                number: number(r, 123),
            }
        });
        let mut beasts: Vec<_> = beasts.collect();
        beasts.sort_by_key(|b| (!b.material, b.level));
        let mut homes = HashMap::<u32, BTreeSet<u32>>::new();
        for r in table("monstergroup.csv")? {
            homes
                .entry(number(&r, 6))
                .or_default()
                .insert(number(&r, 0));
        }
        let areas = table("travelmemo_maplist.csv")?;
        let areas = areas.iter().filter(|r| number(r, 0) > 0);
        let order = areas.clone().map(|r| number(r, 0)).collect();
        let areas = areas.map(|r| {
            let names = [1, 2].map(|i| cell(r, i).to_owned());
            let [area, part] = names;
            (number(r, 0), (area, part, number(r, 3) == 1))
        });
        Ok(Self {
            beasts,
            homes,
            areas: areas.collect(),
            order,
        })
    }

    fn homes(&self, beast: u32) -> impl Iterator<Item = u32> {
        self.homes.get(&beast).into_iter().flatten().copied()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Search {
    levels: [u32; 2],
    name: String,
    item: String,
    /// 0 for all.
    kind: u32,
    elements: u8,
    /// Empty for all of them, and a map for only that one.
    area: String,
    part: String,
    map: Option<u32>,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            levels: [0, 999],
            name: String::new(),
            item: String::new(),
            kind: 0,
            elements: 0x7F,
            area: String::new(),
            part: String::new(),
            map: None,
        }
    }
}

impl Search {
    /// Only the map where the player is.
    fn stand_on(&mut self, map: u32, lairs: &Lairs) {
        if let Some((area, part, _)) = lairs.areas.get(&map) {
            (self.area, self.part) = (area.clone(), part.clone());
            self.map = Some(map);
        }
    }

    /// The monsters that fit, or why there are none.
    fn run(&self, lairs: &Lairs, tables: &Tables) -> std::result::Result<Vec<usize>, &'static str> {
        let named =
            |(&id, item): (&u32, &crate::look::Item)| (item.name == self.item).then_some(id);
        let mut wanted: Vec<u32> = Vec::new();
        let mut why = "GAME_MONSTERGUIDEWND_SEARCH_ERR";
        if !self.item.is_empty() {
            wanted.extend(tables.items.iter().filter_map(named));
            why = "GAME_MONSTERGUIDEWND_SEARCHITEM_ERR2";
            if wanted.is_empty() {
                let parts = tables
                    .items
                    .iter()
                    .filter(|(_, i)| i.name.contains(&self.item));
                wanted.extend(parts.map(|(id, _)| *id));
            }
            if wanted.is_empty() {
                return Err("GAME_MONSTERGUIDEWND_SEARCHITEM_ERR0");
            }
        }
        let [low, high] = [
            self.levels[0].min(self.levels[1]),
            self.levels[0].max(self.levels[1]),
        ];
        // A map without monsters stands for all around it.
        let inhabited = |map: &u32| lairs.homes.values().any(|homes| homes.contains(map));
        let only = self.map.filter(inhabited);
        let there = |map: u32| match (only, lairs.areas.get(&map)) {
            (Some(only), _) => map == only,
            (_, Some((area, part, _))) => {
                *area == self.area && (self.part.is_empty() || *part == self.part)
            }
            _ => false,
        };
        let lives = |id| self.area.is_empty() || lairs.homes(id).any(there);
        let fits = |b: &Beast| {
            (low..=high).contains(&b.level)
                // Only from the start of the name.
                && b.name.starts_with(&self.name)
                && (self.item.is_empty()
                    || b.items.iter().chain(&b.rare).any(|id| wanted.contains(id)))
                && match self.kind {
                    0 => true,
                    BOSS => b.boss,
                    kind => b.kind == kind,
                }
                && self.elements >> b.element & 1 != 0
                && lives(b.id)
        };
        let all = lairs.beasts.iter().enumerate();
        let found: Vec<_> = all.filter(|(_, b)| fits(b)).map(|(i, _)| i).collect();
        if found.is_empty() {
            Err(why)
        } else {
            Ok(found)
        }
    }
}

#[derive(Default)]
pub struct Note {
    /// Bits of the numbers.
    known: Vec<u32>,
    tab: usize,
    /// What is in the fields, what the list was made with, and what is kept for later.
    typed: Search,
    used: Search,
    saved: Search,
    found: Vec<usize>,
    /// Which part of the list shows: all, normal or material ones.
    sort: usize,
    page: usize,
    chosen: usize,
    /// Whether the map of the world shows where the monster lives.
    pub live: bool,
    opens: bool,
    /// A key that was pressed in the list.
    turn: Option<NamedKey>,
    memo: Memo,
    sight: Sight,
    /// Whether the player is on one of the maps of the table.
    here: bool,
    /// To look up when the window opens.
    asked: Option<(u8, u32)>,
}

impl Note {
    /// `0x7945a0`
    pub fn toggle(&mut self, desktop: &mut Desktop) {
        if desktop.window(WINDOW).is_some() {
            self.close(desktop);
        } else {
            self.opens = true;
        }
    }

    fn close(&mut self, desktop: &mut Desktop) {
        desktop.close(WINDOW);
        desktop.close(finder::FINDER);
        self.sight.renew();
        self.live = false;
    }

    pub fn hear(&mut self, news: &Journey) {
        match *news {
            Journey::Known(ref bits) => self.known.clone_from(bits),
            Journey::Learnt(number @ 1..=0x1_0000) => {
                let (word, bit) = ((number as usize - 1) / 32, (number - 1) % 32);
                self.known.resize(self.known.len().max(word + 1), 0);
                self.known[word] |= 1 << bit;
            }
            Journey::LookUp(kind, id) => self.look_up(kind, id),
            _ => {}
        }
    }

    /// Opens with a search: 1 for the name of a monster, 2 for that of an item.
    pub fn look_up(&mut self, kind: u8, id: u32) {
        self.asked = Some((kind, id));
        self.opens = true;
    }

    fn knows(&self, beast: &Beast) -> bool {
        let Some(n) = beast.number.checked_sub(1) else {
            return false;
        };
        let word = self.known.get(n as usize / 32);
        word.is_some_and(|word| word >> (n % 32) & 1 != 0)
    }

    /// The part of the list that shows; all of it if that part is empty.
    fn rows(&self, lairs: &Lairs) -> Vec<usize> {
        let material = |&&i: &&usize| lairs.beasts.get(i).is_some_and(|b| b.material);
        let rows: Vec<usize> = match self.sort {
            1 => self
                .found
                .iter()
                .filter(|i| !material(i))
                .copied()
                .collect(),
            2 => self.found.iter().filter(material).copied().collect(),
            _ => self.found.clone(),
        };
        if rows.is_empty() {
            self.found.clone()
        } else {
            rows
        }
    }

    fn choose_first(&mut self, lairs: &Lairs) {
        self.page = 0;
        self.chosen = self.rows(lairs).first().copied().unwrap_or(0);
        self.turned(lairs);
    }

    /// Another monster is shown.
    fn turned(&mut self, lairs: &Lairs) {
        self.live = false;
        self.sight.renew();
        self.memo
            .turn_to(lairs.beasts.get(self.chosen).map_or(0, |b| b.id));
    }

    /// Not while something is written about the one that shows.
    fn choose(&mut self, chosen: usize, lairs: &Lairs) -> Option<Deed> {
        if self.memo.editing {
            let other = chosen != self.chosen;
            return other.then_some(Deed::Message("GAME_MONSTERGUIDEWND_EDITING_ERR1"));
        }
        self.chosen = chosen;
        self.turned(lairs);
        None
    }

    /// Left and right turn the pages, round and round; up and down go from one end of a page to the other.
    fn go(&mut self, key: NamedKey, lairs: &Lairs) -> Option<Deed> {
        let rows = self.rows(lairs);
        let pages = rows.len().div_ceil(VIEW).max(1);
        let page = match key {
            NamedKey::ArrowLeft => (self.page + pages - 1) % pages,
            NamedKey::ArrowRight => (self.page + 1) % pages,
            _ => self.page,
        };
        let shown = rows.get(page * VIEW..)?;
        let shown = &shown[..shown.len().min(VIEW)];
        let at = shown.iter().position(|&i| i == self.chosen);
        let row = match key {
            NamedKey::ArrowUp => at.unwrap_or(0).checked_sub(1).unwrap_or(shown.len() - 1),
            NamedKey::ArrowDown => at.map_or(0, |at| (at + 1) % shown.len()),
            _ => 0,
        };
        let deed = self.choose(*shown.get(row)?, lairs);
        if deed.is_none() {
            self.page = page;
        }
        deed
    }

    /// Arrows, when the list has them and no field.
    pub fn key(&mut self, key: NamedKey, desktop: &mut Desktop) {
        let arrow = matches!(
            key,
            NamedKey::ArrowLeft | NamedKey::ArrowRight | NamedKey::ArrowUp | NamedKey::ArrowDown
        );
        if arrow && desktop.active() == Some(WINDOW) && desktop.typing().is_none() {
            self.turn = Some(key);
        }
    }

    pub fn keep_in(&mut self, folder: PathBuf) {
        self.memo.folder = folder;
    }

    pub fn figure(&mut self) -> Option<&mut Figure> {
        self.sight.figure()
    }

    pub fn over(&self, desktop: &mut Desktop) -> bool {
        let under = desktop.under();
        let (x, y) = desktop.cursor;
        let at = desktop.window(WINDOW).map_or((0, 0), |w| w.at);
        under.is_some_and(|(id, _)| id == WINDOW) && Sight::holds((x - at.0, y - at.1))
    }

    /// `own`: how the player looks.
    pub fn update(
        &mut self,
        dt: f32,
        own: impl FnOnce() -> Body,
        control: bool,
        map: &Map,
        desktop: &mut Desktop,
        (tables, loader): (&Tables, &mut Loader),
    ) {
        let beast = tables.lore.lairs.beasts.get(self.chosen);
        let beast = beast.filter(|_| desktop.window(WINDOW).is_some());
        let Some((beast, monster)) = beast.and_then(|b| Some((b, tables.monsters.get(&b.id)?)))
        else {
            self.sight.renew();
            return;
        };
        let held = desktop.pressed().filter(|c| c.0 == WINDOW).map(|c| c.1);
        let known = beast.always_known || self.knows(beast);
        let who = (monster, beast.mirror.then(own), known);
        let hands = (held, desktop.cursor, control);
        self.sight.update(dt, who, hands, map, (tables, loader));
    }

    pub fn draw(&mut self, renderer: &Renderer, painter: &mut Painter) {
        self.sight.draw(renderer, painter);
    }

    /// With nothing found the list stays as it was.
    fn search(&mut self, wanted: Search, lairs: &Lairs, tables: &Tables) -> Option<Deed> {
        match wanted.run(lairs, tables) {
            Ok(found) => {
                (self.found, self.used) = (found, wanted.clone());
                self.typed = wanted;
                self.sort = 0;
                self.choose_first(lairs);
                None
            }
            Err(key) => {
                let item = self.typed.item.clone();
                self.typed = self.used.clone();
                Some(Deed::Told(key, item))
            }
        }
    }

    /// What was chosen on this page, and nothing of the others.
    fn page_only(&self) -> Search {
        let (typed, mut one) = (self.typed.clone(), Search::default());
        match self.tab {
            0 => one.levels = typed.levels,
            1 => one.name = typed.name,
            2 => one.item = typed.item,
            3 => one.elements = typed.elements,
            4 => one.kind = typed.kind,
            _ => (one.area, one.part, one.map) = (typed.area, typed.part, typed.map),
        }
        one
    }

    /// A type or a place was chosen from a menu.
    pub fn turn_to(&mut self, menu: u16, row: u32, lairs: &Lairs) {
        match menu {
            TYPES => self.typed.kind = row,
            _ => self.place(menu, row, lairs),
        }
    }

    /// Where the player is, and the level.
    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        (map, level): (u32, u32),
        tables: &Tables,
        texts: &Texts,
    ) -> Vec<Deed> {
        let lairs = &tables.lore.lairs;
        self.read(desktop);
        if window == finder::FINDER {
            let deed = self.find(control, desktop, (map, level), tables, texts);
            self.write(desktop);
            return deed.into_iter().collect();
        }
        let editing = self.memo.editing;
        let pages = self.rows(lairs).len().div_ceil(VIEW);
        let last = pages.saturating_sub(1);
        let deed = match control {
            CLOSE => {
                self.close(desktop);
                None
            }
            tab @ TABS..ROWS => {
                self.tab = usize::from(tab - TABS);
                None
            }
            row @ ROWS..TYPES => {
                let at = self.page * VIEW + usize::from(row - ROWS);
                // The arrows are for the list now.
                if let Some(window) = desktop.window(WINDOW) {
                    window.focus_on(TABS);
                }
                let chosen = self.rows(lairs).get(at).copied();
                chosen.and_then(|chosen| self.choose(chosen, lairs))
            }
            TYPE => Some(types(texts)),
            OWN_LEVEL => {
                self.typed.levels = around(level);
                None
            }
            element @ ELEMENTS..OWN_MAP => {
                self.typed.elements ^= 1 << (element - ELEMENTS);
                None
            }
            OWN_MAP => {
                self.typed.stand_on(map, lairs);
                None
            }
            finder::OPEN => {
                self.open_finder(desktop, texts);
                None
            }
            memo::BUTTON => {
                let kept = desktop.window(WINDOW).map(|w| self.memo.toggle(w));
                (kept == Some(false)).then_some(Deed::Line("GAME_MAIL_FAILED_MAKE_FILE"))
            }
            sight::RESET => {
                self.sight.reset();
                None
            }
            OK if desktop.window(WINDOW).and_then(|w| w.focused_id()) == Some(PAGE) => {
                let page = desktop.window(WINDOW).and_then(|w| w.control(PAGE));
                let page = match page.map(|c| &c.kind) {
                    Some(Kind::Input(input)) => input.text().parse().unwrap_or(1),
                    _ => 1,
                };
                self.page = page.clamp(1, last + 1) - 1;
                None
            }
            OK | SEARCH | FILTER if editing => {
                Some(Deed::Message("GAME_MONSTERGUIDEWND_EDITING_ERR2"))
            }
            RESET if editing => Some(Deed::Message("GAME_MONSTERGUIDEWND_EDITING_ERR3")),
            OK | SEARCH => self.search(self.page_only(), lairs, tables),
            FILTER => self.search(self.typed.clone(), lairs, tables),
            RESET => self.search(Search::default(), lairs, tables),
            PAGES..LIVE_MAP => {
                self.page = match control - PAGES {
                    0 if self.page == 0 => last,
                    0 => self.page.saturating_sub(5),
                    1 => self.page.checked_sub(1).unwrap_or(last),
                    2 if self.page >= last => 0,
                    2 => self.page + 1,
                    _ if self.page >= last => 0,
                    _ => (self.page + 5).min(last),
                };
                None
            }
            LIVE_MAP => {
                self.live = lairs.beasts.get(self.chosen).is_some_and(|beast| {
                    let told = |m: &u32| lairs.areas.get(m).is_some_and(|(.., hidden)| !hidden);
                    let mut homes = lairs.homes(beast.id).filter(told);
                    homes.any(|map| (0..3).any(|world| tables.atlas.lair(map, world).is_some()))
                });
                // It is only opened or brought to the front here, never closed.
                let shut = desktop.window(WORLD).is_none();
                if !shut {
                    desktop.activate(WORLD);
                }
                let mut deeds: Vec<_> = shut.then_some(Deed::World).into_iter().collect();
                if !self.live {
                    deeds.push(Deed::Message("GAME_WORLDMAP_MONSTER_POINT_NOT_DATA"));
                }
                return deeds;
            }
            sort @ SORTS..=0x2886 => {
                self.sort = usize::from(sort - SORTS);
                self.choose_first(lairs);
                None
            }
            _ => None,
        };
        self.write(desktop);
        deed.into_iter().collect()
    }

    fn write(&self, desktop: &mut Desktop) {
        for id in WINDOWS {
            let window = desktop.window(id);
            for control in window.into_iter().flat_map(|w| &mut w.controls) {
                let text = match control.id {
                    LOW | finder::LOW => self.typed.levels[0].to_string(),
                    HIGH | finder::HIGH => self.typed.levels[1].to_string(),
                    NAME | finder::NAME => self.typed.name.clone(),
                    ITEM | finder::ITEM => self.typed.item.clone(),
                    PAGE => (self.page + 1).to_string(),
                    _ => continue,
                };
                if let Kind::Input(input) = &mut control.kind {
                    input.set(&text);
                }
            }
        }
    }

    /// The fields: only what is in them now counts.
    fn read(&mut self, desktop: &mut Desktop) {
        for id in WINDOWS {
            let window = desktop.window(id);
            for control in window.into_iter().flat_map(|w| &w.controls) {
                let Kind::Input(input) = &control.kind else {
                    continue;
                };
                let level = || input.text().parse().unwrap_or(0);
                match control.id {
                    LOW | finder::LOW => self.typed.levels[0] = level(),
                    HIGH | finder::HIGH => self.typed.levels[1] = level(),
                    NAME | finder::NAME => self.typed.name = input.text(),
                    ITEM | finder::ITEM => self.typed.item = input.text(),
                    _ => {}
                }
            }
        }
    }

    /// The maps where the monster lives, and whether it is material, for the map of the world.
    pub fn homes(&self, lairs: &Lairs) -> Vec<(u32, bool)> {
        let beast = lairs.beasts.get(self.chosen).filter(|_| self.live);
        let homes = beast.into_iter().flat_map(|beast| {
            let homes = lairs
                .homes(beast.id)
                .filter(|m| lairs.areas.contains_key(m));
            homes.map(|map| (map, beast.material))
        });
        homes.collect()
    }

    pub fn prepare(
        &mut self,
        map: u32,
        desktop: &mut Desktop,
        (tables, texts): (&Tables, &Texts),
        painter: &Painter,
    ) -> Option<Deed> {
        let lairs = &tables.lore.lairs;
        self.here = lairs.areas.contains_key(&map);
        let (mut deed, page) = (None, self.page);
        if std::mem::take(&mut self.opens) {
            let title = texts.get("GAME_MONSTERGUIDEWND_TITTLE");
            desktop.close(WINDOW);
            desktop.open(Window {
                plain: true,
                ..frame(desktop, WINDOW, (714, 561), title, Some((120, 120)))
            });
            if self.found.is_empty() {
                self.search(Search::default(), lairs, tables);
            }
            self.turned(lairs);
            let mut wanted = Search::default();
            match self.asked.take() {
                Some((1, id)) => {
                    let monster = tables.monsters.get(&id);
                    wanted.name = monster.map_or(String::new(), |m| m.name.clone());
                    self.tab = 1;
                }
                Some((2, id)) => {
                    let item = tables.items.get(&id);
                    wanted.item = item.map_or(String::new(), |i| i.name.clone());
                    self.tab = 2;
                }
                _ => {}
            }
            if wanted != Search::default() {
                deed = self.search(wanted, lairs, tables);
            }
        } else {
            self.read(desktop);
        }
        if let Some(key) = self.turn.take() {
            deed = self.go(key, lairs);
            if self.page != page {
                self.write(desktop);
            }
        }
        let detailed = desktop.window(finder::FINDER).is_some();
        let window = desktop.window(WINDOW)?;
        self.fill(window, detailed, tables, texts, painter);
        self.fill_finder(desktop, texts, painter);
        deed
    }

    /// `detailed`: the conditions are in the other window.
    fn fill(
        &mut self,
        window: &mut Window,
        detailed: bool,
        tables: &Tables,
        texts: &Texts,
        painter: &Painter,
    ) {
        let lairs = &tables.lore.lairs;
        let word = |key: &str| texts.get(&format!("GAME_MONSTERGUIDEWND_{key}"));
        let put = |at, text: &str, color| Art::Text(Font::Small, at, text.to_owned(), color, false);
        let search = match detailed {
            true => word("SEARCH_DETAIL"),
            false => word(&format!("SEARCH_{}", self.tab)),
        };
        let place = [14, 38, 228, 12];
        // The lines are in `0x7998d0`.
        let line = |u, to| Art::Stretch(Sprite(Sheet::Frames, [u, 84, 16, 16]), to);
        let mut art = vec![
            line(16, [1, 35, 713, 51]),
            line(16, [1, 60, 713, 76]),
            line(32, [230, 60, 246, 560]),
            text(painter, place, Font::Small, search, DARK_BROWN, At::Shade),
        ];
        let mut controls = Vec::new();
        for (n, (u, v)) in [(0, 0), (80, 0), (160, 32), (160, 0), (0, 32), (80, 32)]
            .into_iter()
            .enumerate()
        {
            let x = 1 + 80 * n as i32;
            let rect = [x, 20, x + 80, 36];
            let v = if n == self.tab { v + 16 } else { v };
            art.push(Art::Sprite(Sprite(Sheet::Worlds, [u, v, 80, 16]), (x, 20)));
            let tip = word(&format!("TAB{n}")).to_owned();
            controls.push(spot(TABS + n as u16, rect, tip));
        }
        let button = |id, rect, sheet, at| Control::button(id, rect, sheet, at);
        if !detailed {
            self.fields(&mut art, &mut controls, texts, painter);
        }
        controls.push(button(
            finder::OPEN,
            [545, 17, 80, 16],
            Sheet::Worlds,
            (0, 160),
        ));
        let changed = self.typed != self.used;
        let filtered = self.used != Search::default();
        controls.extend([
            button(SEARCH, [444, 40, 80, 16], Sheet::Worlds, (80, 160)).when(changed && !detailed),
            button(RESET, [530, 40, 80, 16], Sheet::Places, (0, 0)).when(filtered && !detailed),
            button(FILTER, [616, 40, 80, 16], Sheet::Worlds, (160, 176))
                .when(changed && filtered && !detailed),
        ]);

        let rows = self.rows(lairs);
        art.push(Art::Field([6, 66, 225, 518]));
        let view = rows.iter().skip(self.page * VIEW).take(VIEW);
        for (row, &i) in view.enumerate() {
            let Some(beast) = lairs.beasts.get(i) else {
                continue;
            };
            let y = 69 + STEP * row as i32;
            let icon = match (beast.always_known, self.knows(beast), beast.material) {
                (true, ..) => [72, 84, 12, 12],
                (_, true, false) => [208, 168, 16, 16],
                (_, true, true) => [48, 84, 12, 12],
                (_, false, false) => [224, 168, 16, 16],
                (_, false, true) => [208, 72, 12, 12],
            };
            art.push(Art::Stretch(
                Sprite(Sheet::Frames, icon),
                [10, y, 22, y + 12],
            ));
            let color = if i == self.chosen { BLUE } else { WHITE };
            art.push(put((26, y), painter.small.cut(&beast.name, 192), color));
            let rect = [25, y - 1, 223, y - 1 + STEP];
            controls.push(spot(ROWS + row as u16, rect, String::new()));
        }
        let pages = rows.len().div_ceil(VIEW);
        let mut input = Input::plain(2, &painter.small);
        input.digits = true;
        input.set(&(self.page + 1).to_string());
        controls.push(Control {
            id: PAGE,
            rect: [86, 519, 110, 535],
            kind: Kind::Input(input),
        });
        art.push(put((113, 522), &format!("/  {pages}"), BROWN));
        for (n, (x, u)) in [(42, 16), (62, 0), (155, 32), (175, 48)]
            .into_iter()
            .enumerate()
        {
            // The original has another look for a pressed one, in another sheet.
            let looks = [0, 40, 0, 40, 0];
            controls.push(
                button(PAGES + n as u16, [x, 520, 16, 16], Sheet::Part23, (u, 240)).looks(looks),
            );
        }
        let material = |&i: &usize| lairs.beasts.get(i).is_some_and(|b| b.material);
        let there = [
            true,
            self.found.iter().any(|i| !material(i)),
            self.found.iter().any(material),
        ];
        for (n, v) in [57, 111, 165].into_iter().enumerate() {
            let x = 7 + 73 * n as i32;
            let v = if n == self.sort { v + 18 } else { v };
            let looks = if n == self.sort {
                [0; 5]
            } else {
                [0, 2, 0, 1, 2]
            };
            let one = button(SORTS + n as u16, [x, 537, 72, 18], Sheet::Places, (184, v));
            controls.push(one.looks(looks).when(there[n]));
        }

        art.extend(self.sight.art());
        let tag = |x, key, color| {
            text(
                painter,
                [x, 401, 48, 12],
                Font::Small,
                word(key),
                color,
                At::Shade,
            )
        };
        art.push(tag(457, "INFO_TAG_MEMO", DARK_BROWN));
        if self.memo.editing {
            art.push(tag(609, "INFO_TAG_EDITING", EDITING));
        }
        controls.extend(self.memo.controls(window, painter));
        if let Some(beast) = lairs.beasts.get(self.chosen) {
            self.about(beast, &mut art, tables, texts, painter);
            let known = beast.always_known || self.knows(beast);
            controls.extend(Sight::controls(known, beast.material));
            let live = button(LIVE_MAP, [670, 95, 32, 32], Sheet::Places, (48, 80));
            controls.push(live.looks([0, 1, 1, 0, 2]));
        }
        controls.push(cross(714));
        window.art = art;
        window.refill(controls);
    }

    /// The row below the tabs.
    fn fields(
        &self,
        art: &mut Vec<Art>,
        controls: &mut Vec<Control>,
        texts: &Texts,
        painter: &Painter,
    ) {
        let letters: &Text = &painter.small;
        let put = |at, text: &str, color| Art::Text(Font::Small, at, text.to_owned(), color, false);
        let field = |id, x, width, most, text: &str| {
            let mut input = Input::plain(most, letters);
            (input.ascii, input.digits) = (false, most == 3);
            input.set(text);
            let rect = [x, 40, x + width, 56];
            let kind = Kind::Input(input);
            Control { id, rect, kind }
        };
        let typed = &self.typed;
        match self.tab {
            0 => {
                let [low, high] = typed.levels.map(|n| n.to_string());
                controls.push(field(LOW, 96, 29, 3, &low));
                controls.push(field(HIGH, 150, 29, 3, &high));
                art.push(put((130, 42), "~", BROWN));
                let own = Control::button(OWN_LEVEL, [191, 41, 14, 14], Sheet::Worlds, (0, 224));
                controls.push(own.looks([0, 10, 20, 30, 0]));
            }
            1 => controls.push(field(NAME, 96, 198, 16, &typed.name)),
            2 => controls.push(field(ITEM, 96, 222, 18, &typed.item)),
            3 => {
                controls.extend(elements(ELEMENTS, (96, 42), typed.elements));
            }
            4 => {
                let (place, name) = ([92, 38, 48, 12], kind_name(typed.kind, texts));
                art.push(text(painter, place, Font::Small, name, WHITE, At::Shade));
                let more = Control::button(TYPE, [200, 41, 14, 14], Sheet::Arrows, (54, 160));
                controls.push(more.looks([0, 1, 2, 3, 0]));
            }
            _ => {
                let own = Control::button(OWN_MAP, [96, 40, 80, 16], Sheet::Worlds, (160, 96));
                controls.push(own.when(self.here));
                let none = || texts.get("GAME_MONSTERGUIDEWND_MAP_MSG").to_owned();
                let name = typed.map.map_or_else(none, |map| texts.map(map));
                art.push(put((190, 42), &name, BROWN));
            }
        }
    }

    fn about(
        &self,
        beast: &Beast,
        art: &mut Vec<Art>,
        tables: &Tables,
        texts: &Texts,
        painter: &Painter,
    ) {
        let word = |key: &str| texts.get(&format!("GAME_MONSTERGUIDEWND_{key}"));
        let put = |x, y, line: &str, color, at| {
            text(painter, [x, y, 48, 12], Font::Small, line, color, at)
        };
        let (place, name) = ([235, 65, 224, 14], &*beast.name);
        art.push(text(painter, place, Font::Usual, name, BROWN, At::Left));
        let element = word(&format!("ELEM{}", beast.element));
        let rows = [
            (word("SEARCH_0"), &*beast.level.to_string()),
            (word("INFO_PARAMTAG_EXP"), &beast.experience),
            (word("INFO_PARAMTAG_JOB"), &beast.job_experience),
            (word("SEARCH_3"), element),
            (word("SEARCH_4"), kind_name(beast.kind, texts)),
            (
                "",
                if beast.boss {
                    kind_name(BOSS, texts)
                } else {
                    ""
                },
            ),
        ];
        for (n, (tag, value)) in rows.into_iter().enumerate() {
            let y = 95 + 18 * n as i32;
            art.push(put(243, y, tag, WHITE, At::Shade));
            art.push(put(313, y, value, WHITE, At::RightShade));
        }
        let names = |ids: &[u32]| {
            let name = |id: &u32| match id {
                0 => Some("\u{FF1F}".repeat(3)),
                id => Some(tables.items.get(id)?.name.clone()),
            };
            ids.iter().filter_map(name).collect::<Vec<_>>()
        };
        art.push(put(232, 401, word("INFO_TAG_ITEM"), DARK_BROWN, At::Shade));
        let list = names(&beast.items).into_iter().enumerate();
        art.extend(list.map(|(n, name)| put(237, 416 + 13 * n as i32, &name, BROWN, At::Left)));
        let who = match beast.kind {
            _ if beast.open => word("RACE_RARE13"),
            OTHER => "",
            11 => word("RACE_RARE11"),
            kind => kind_name(kind, texts),
        };
        let tag = match who {
            "" => word("INFO_TAG_NORAREITEM").to_owned(),
            who => fill(word("INFO_TAG_RAREITEM"), &[who]),
        };
        art.push(put(232, 504, &tag, DARK_BROWN, At::Shade));
        let list = names(&beast.rare).into_iter().enumerate();
        art.extend(list.map(|(n, name)| put(237, 519 + 13 * n as i32, &name, GREEN, At::Left)));
    }
}

/// The rows of the menu of types.
fn types(texts: &Texts) -> Deed {
    let rows = (0..=BOSS).map(|n| (kind_name(n, texts).to_owned(), n));
    Deed::Menu(TYPES, rows.collect())
}

/// Monsters that are good for somebody of this level.
fn around(level: u32) -> [u32; 2] {
    [level.saturating_sub(5), level + 5]
}

/// Seven buttons, by the bits of `on`.
fn elements(first: u16, (x, y): (i32, i32), on: u8) -> impl Iterator<Item = Control> {
    // On, and off.
    let looks = [
        ((0, 116), (24, 116)),
        ((0, 80), (0, 128)),
        ((0, 92), (0, 140)),
        ((24, 80), (24, 128)),
        ((0, 104), (0, 152)),
        ((24, 92), (24, 140)),
        ((24, 104), (24, 152)),
    ];
    (0..).zip(looks).map(move |(n, (lit, dark))| {
        let at = if on >> n & 1 != 0 { lit } else { dark };
        let rect = [x + 30 * i32::from(n), y, 24, 12];
        let one = Control::button(first + n, rect, Sheet::Places, at);
        one.looks([0; 5])
    })
}

fn kind_name(kind: u32, texts: &Texts) -> &str {
    texts.get(&format!("GAME_MONSTERGUIDEWND_RACE{kind}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_list_is_searched() {
        let data = Path::new("../../data");
        let tables = Tables::open(data).unwrap();
        let texts = Texts::open(data).unwrap();
        let mut desktop = Desktop::default();
        let mut note = Note::default();
        note.search(Search::default(), &tables.lore.lairs, &tables);
        assert_eq!(note.found.len(), 1264);
        assert!(tables.lore.lairs.beasts[note.chosen].material);
        let count = |note: &Note| note.rows(&tables.lore.lairs).len();
        let mut click = |note: &mut Note, control| {
            note.command(
                (WINDOW, control),
                &mut desktop,
                (10_023_000, 7),
                &tables,
                &texts,
            )
        };
        // Over the ends: one page wraps, five stop there first.
        click(&mut note, PAGES);
        assert_eq!(note.page, 39);
        click(&mut note, PAGES + 2);
        assert_eq!(note.page, 0);
        click(&mut note, PAGES + 3);
        assert_eq!(note.page, 5);
        click(&mut note, SORTS + 2);
        assert_eq!((count(&note), note.page), (135, 0));

        click(&mut note, OWN_LEVEL);
        click(&mut note, SEARCH);
        assert_eq!(note.used.levels, [2, 12]);
        let near = note.found.len();
        assert!(
            note.found
                .iter()
                .all(|&i| (2..=12).contains(&tables.lore.lairs.beasts[i].level))
        );
        // Only fire, among those.
        (note.tab, note.typed.elements) = (3, 0b10);
        click(&mut note, FILTER);
        assert!(note.found.len() < near);
        // What is not there changes nothing.
        let before = note.found.clone();
        (note.tab, note.typed.name) = (1, "Nobody".into());
        let told = Deed::Told("GAME_MONSTERGUIDEWND_SEARCH_ERR", String::new());
        assert_eq!(click(&mut note, SEARCH), [told]);
        assert_eq!(note.found, before);
        assert_eq!(note.typed, note.used);

        let row = tables
            .lore
            .lairs
            .beasts
            .iter()
            .find(|b| b.number == 270)
            .unwrap();
        assert!(!note.knows(row));
        note.hear(&Journey::Learnt(270));
        assert!(note.knows(row));
        assert!(
            row.boss
                && row.element == 4
                && row.items.len() == 6
                && row.rare == [10_020_350, 10_049_500]
        );
    }
    #[test]
    fn arrows_and_the_memo() {
        let data = Path::new("../../data");
        let tables = Tables::open(data).unwrap();
        let lairs = &tables.lore.lairs;
        let mut note = Note::default();
        note.search(Search::default(), lairs, &tables);
        let rows = note.rows(lairs);
        note.go(NamedKey::ArrowUp, lairs);
        assert_eq!((note.page, note.chosen), (0, rows[VIEW - 1]));
        note.go(NamedKey::ArrowDown, lairs);
        assert_eq!(note.chosen, rows[0]);
        note.go(NamedKey::ArrowLeft, lairs);
        assert_eq!((note.page, note.chosen), (39, rows[39 * VIEW]));
        note.go(NamedKey::ArrowDown, lairs);
        note.go(NamedKey::ArrowRight, lairs);
        assert_eq!((note.page, note.chosen), (0, rows[0]));
        note.memo.editing = true;
        let told = Deed::Message("GAME_MONSTERGUIDEWND_EDITING_ERR1");
        assert_eq!(note.go(NamedKey::ArrowRight, lairs), Some(told));
        assert_eq!((note.page, note.chosen), (0, rows[0]));
        assert_eq!(note.choose(rows[0], lairs), None);
    }
}
