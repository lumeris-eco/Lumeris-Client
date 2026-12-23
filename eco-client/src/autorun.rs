//! Walking on its own: where to, how far it is, and the window for it.
//!
//! From eco.exe: steps from map to map `0x539ec0`, in a map `0x53cd50`, from point to point `0x539c70`, start `0x53ceb0`, end `0x53a2d0`, blocked
//! `0x53d8d0`. Window `0x64d080`, `0x64db30`, `0x64dfc0`, `0x64d910`, `0x64f4c0` and `0x64e980`, choosing `0x64ee90`, the line on the map `0x64cb90` and
//! `0x64ca80`, the own arrow there `0x64c770`.

use crate::fight::approach;
use crate::info::Texts;
use crate::journey::{Deed, spot};
use crate::look::Tables;
use crate::quests::fill;
use crate::roads::{NOT_FOUND, NOT_HERE, Roads, Way, Ways, distance};
use crate::text::BROWN;
use crate::ui::{
    Art, At, CANCEL, CLOSE, Command, Control, Desktop, Font, Kind, OK, Painter, Sheet, Sprite,
    Window, text,
};
use crate::world_map::{Atlas, Here};
use eco_assets::map::Map;
use eco_render::ui::TextureId;
use std::collections::VecDeque;

pub const WINDOW: u16 = 12_000;
/// `0xbe` in the original, which is the small map here.
pub const START_BOX: u16 = 0xBF;
pub const ROUTE_BOX: u16 = 0xC0;
pub const WINDOWS: [u16; 3] = [WINDOW, START_BOX, ROUTE_BOX];

const PREVIOUS: u16 = 0x2EE1;
const NEXT: u16 = 0x2EE2;
const START: u16 = 0x2EE5;
const BAR: u16 = 0x2EE6;
const ROWS: u16 = 0x100;
const PLACES: u16 = 0x200;
/// The rest of the map.
const NOWHERE: u16 = 0x2EE7;
/// The menu of maps in one place.
pub const MAPS: u16 = 0x541;

const PAGE: usize = 10;
const VIEW: usize = 8;
/// Only for those of race 3.
const FOR_DEM: u32 = 10_042_800;
const DEM: u32 = 3;
const RED: u32 = 0xFFFF_0000;

type Cell = (i32, i32);

/// The effects of a start, an arrival and a stop.
const BEGINS: u32 = 4552;
const ARRIVES: u32 = 4553;
const STOPS: u32 = 4554;

#[derive(Debug, PartialEq, Eq)]
pub enum Order {
    Walk(Cell),
    /// Around the own character.
    Effect(u32),
    Line(&'static str),
    Talk(u32),
    /// The event under the player, which does not happen by itself to one who stands there already.
    Touch,
}

/// The last cell of all, in the map that it goes to.
#[derive(Clone, Copy)]
pub struct End {
    pub cell: Cell,
    pub npc: Option<u32>,
    /// A way out near the cell will do as well.
    pub snaps: bool,
}

/// Where the player is, and what one can know of the ways there.
pub struct Place<'a> {
    pub ways: &'a Ways<'a>,
    pub land: &'a Map,
    pub roads: &'a Roads,
    pub atlas: &'a Atlas,
    pub map: u32,
    pub own: Cell,
}

#[derive(Default)]
pub struct Run {
    /// Gates that are still to come.
    route: VecDeque<i32>,
    /// The map that the route leads to, and what it costs.
    pub to: u32,
    pub cost: i32,
    pub end: Option<End>,
    /// Points that are still to come in this map, and the cell after them.
    path: VecDeque<i32>,
    goal: Cell,
    npc: Option<u32>,
    /// Where the player was sent.
    leg: Option<Cell>,
    /// It stood on the event of the goal from the start.
    on_event: bool,
    /// At a gate, until another map is there.
    waits: bool,
    arrived: bool,
}

impl Run {
    pub fn on(&self) -> bool {
        self.leg.is_some() || self.waits
    }

    /// Something is to be done each frame.
    pub fn active(&self) -> bool {
        self.on() || self.arrived
    }

    /// The cell that the player walks to in this map.
    pub fn goal(&self) -> Option<Cell> {
        self.on().then_some(self.goal)
    }

    /// The map that a way was found to.
    pub fn target(&self) -> Option<u32> {
        (!self.route.is_empty()).then_some(self.to)
    }

    pub fn stop(&mut self) -> Vec<Order> {
        let on = self.on();
        *self = Self::default();
        match on {
            true => vec![Order::Effect(STOPS), Order::Line("GAME_ROUTESEARCH_STOP")],
            false => Vec::new(),
        }
    }

    /// Another map is being loaded.
    pub fn leave(&mut self) {
        match self.on() && (self.waits || !self.route.is_empty()) {
            true => self.arrived = true,
            false => *self = Self::default(),
        }
        self.leg = None;
    }

    /// Finds the way to another map, but does not go yet.
    pub fn find(&mut self, place: &Place, to: u32) -> Result<(), &'static str> {
        let at = (place.map, place.own);
        let found = place.roads.route(place.ways, at, to, place.atlas);
        let (route, cost) = found.inspect_err(|_| *self = Self::default())?;
        *self = Self {
            route,
            cost,
            to,
            end: self.end,
            ..Self::default()
        };
        Ok(())
    }

    pub fn begin(&mut self, place: &Place) -> Vec<Order> {
        let mut orders = vec![Order::Effect(BEGINS)];
        orders.extend(self.next_gate(place, false));
        orders
    }

    fn next_gate(&mut self, place: &Place, arrived: bool) -> Vec<Order> {
        self.waits = false;
        let roads = place.roads;
        let map = |id| roads.gates.get(&id).map_or(0, |gate| gate.map);
        if arrived {
            self.route.pop_front();
            if let (Some(&first), Some(&last)) = (self.route.front(), self.route.back()) {
                if map(first) / 100 == place.map / 100 {
                    self.route.pop_front();
                } else if self.find(place, map(last)).is_err() {
                    self.waits = true;
                    return self.stop();
                }
            }
        }
        while self.route.len() > 1 && roads.linked(self.route[0], self.route[1]) {
            self.route.pop_front();
        }
        if let Some(first) = self.route.front() {
            let Some(&(id, cell, npc)) = place.ways.gates.iter().find(|g| g.0 == *first) else {
                *self = Self::default();
                return Vec::new();
            };
            return self.go(place, cell, npc.then_some(id as u32), true);
        }
        let Some(end) = self.end.take() else {
            return self.arrive();
        };
        let cell = match end.snaps {
            true => place.ways.snapped(end.cell),
            false => end.cell,
        };
        self.go(place, cell, end.npc, end.npc.is_none())
    }

    fn arrive(&mut self) -> Vec<Order> {
        let talks = self.npc.map(Order::Talk);
        *self = Self::default();
        [Order::Effect(ARRIVES)].into_iter().chain(talks).collect()
    }

    /// To a cell of this map.
    fn go(&mut self, place: &Place, cell: Cell, npc: Option<u32>, snap: bool) -> Vec<Order> {
        let at = (place.map, place.own);
        let found = place.ways.to_cell(place.roads, at, cell, snap, place.atlas);
        match found {
            Ok(Way::Inside(path)) => self.path = path,
            // Not again for the first gate of such a way.
            Ok(Way::Around(route)) if self.route.is_empty() => {
                (self.route, self.to) = (route, place.map);
                self.end = Some(End {
                    cell,
                    npc,
                    snaps: false,
                });
                return self.next_gate(place, false);
            }
            other => {
                *self = Self::default();
                return vec![Order::Line(other.err().unwrap_or(NOT_FOUND))];
            }
        }
        (self.goal, self.npc) = (cell, npc);
        self.on_event = self.at_event(place);
        vec![self.walk(place)]
    }

    /// The player stands on what happens at the goal.
    fn at_event(&self, place: &Place) -> bool {
        let event = |at| place.land.cell(at).map_or(0, |c| c.event);
        event(self.goal) > 0 && event(self.goal) == event(place.own)
    }

    /// To the next point that matters.
    fn walk(&mut self, place: &Place) -> Order {
        place.ways.shorten(place.own, &mut self.path, self.goal);
        let point = self.path.front().and_then(|&id| place.ways.node(id));
        let near = |_| approach(place.land, place.own, self.goal, 3);
        let to = match point {
            Some(node) => node.cell,
            None => self.npc.and_then(near).unwrap_or(self.goal),
        };
        self.leg = Some(to);
        Order::Walk(to)
    }

    /// The next frame. `goes`: the player walks, and to which cell.
    pub fn update(&mut self, place: &Place, goes: Option<Cell>) -> Vec<Order> {
        if std::mem::take(&mut self.arrived) {
            return self.next_gate(place, true);
        }
        let Some(leg) = self.leg else {
            // Somebody who has enough of waiting walks away.
            return match goes {
                Some(_) if self.waits => self.stop(),
                _ => Vec::new(),
            };
        };
        let there = self.at_event(place);
        if !there {
            match goes {
                Some(cell) if cell == leg => return Vec::new(),
                None if place.own == leg => {}
                _ => return self.stop(),
            }
            if self.path.pop_front().is_some() {
                return vec![self.walk(place)];
            }
        }
        self.path.clear();
        self.leg = None;
        if self.route.is_empty() {
            return self.arrive();
        }
        self.waits = true;
        match self.npc {
            Some(npc) => vec![Order::Talk(npc)],
            None if self.on_event => vec![Order::Touch],
            None => Vec::new(),
        }
    }

    /// Seconds to the end, at so many units each.
    fn seconds(&self, place: &Place, speed: f32) -> i32 {
        let left = match self.on() {
            false => self.cost,
            true => {
                let last = self.path.back().and_then(|&id| place.ways.node(id));
                let last = distance(last.map_or(place.own, |n| n.cell), self.goal);
                let inside = place.ways.length(place.own, &self.path) + last;
                inside as i32 + place.roads.rest(&self.route)
            }
        };
        (left as f32 * 100.0 / speed.max(1.0)) as i32
    }
}

/// What the window shows of the way that was last found.
#[derive(Default)]
pub struct Panel {
    page: usize,
    /// The maps on the way.
    maps: Vec<u32>,
    gold: u32,
    items: Vec<u32>,
    pub opens: bool,
    seconds: i32,
    /// Since that was last counted.
    age: f32,
}

/// Of the cells that the map of the world is made of.
fn square((x, y): Cell) -> Cell {
    ((x + 16) / 44, (y + 36) / 44)
}

/// The piece of a line with these sides open: top, bottom, right, left.
fn piece(open: u8, passed: bool) -> Sprite {
    let i = match open {
        1 => 9,
        2 => 7,
        3 => 1,
        4 => 6,
        5 => 4,
        6 => 3,
        8 => 8,
        9 => 5,
        10 => 2,
        _ => 0,
    };
    let (sheet, u, v) = match (passed, i) {
        (false, 0..=5) => (Sheet::Part36, 46 + 23 * i, 0),
        (false, _) => (Sheet::Part36, 46 + 23 * (i - 6), 23),
        (true, 0..=5) => (Sheet::Part38, 67 + 23 * i, 85),
        (true, _) => (Sheet::Part38, 67 + 23 * (i - 6), 108),
    };
    Sprite(sheet, [u, v, 23, 23])
}

/// The squares from map to map, first across and then down, and which stretch each belongs to.
fn squares(maps: &[Cell]) -> Vec<(Cell, usize)> {
    let mut all = Vec::new();
    for (i, pair) in maps.windows(2).enumerate() {
        let (mut at, to) = (pair[0], pair[1]);
        while at != to {
            all.push((at, i));
            match at.0 == to.0 {
                false => at.0 += (to.0 - at.0).signum(),
                true => at.1 += (to.1 - at.1).signum(),
            }
        }
    }
    let last = maps.len().saturating_sub(2);
    all.extend(maps.last().map(|&at| (at, last)));
    all
}

/// Which side of a square another one is at.
fn side(from: Cell, to: Cell) -> u8 {
    match (to.0 - from.0, to.1 - from.1) {
        (0, ..0) => 1,
        (0, _) => 2,
        (1.., _) => 4,
        _ => 8,
    }
}

impl Panel {
    /// `can`: of the map that the player is in.
    pub fn toggle(&mut self, desktop: &mut Desktop, can: bool) -> Option<Deed> {
        if desktop.window(WINDOW).is_some() {
            desktop.close(WINDOW);
            return None;
        }
        self.opens = can;
        (!can).then_some(Deed::Line(crate::roads::NO_WAYS))
    }

    /// Takes over what was found.
    pub fn show(&mut self, run: &Run, roads: &Roads) {
        let gates: Vec<_> = run
            .route
            .iter()
            .filter_map(|id| roads.gates.get(id))
            .collect();
        self.maps = gates.iter().map(|gate| gate.map).collect();
        self.maps.dedup();
        let left = gates.windows(2).filter(|pair| pair[0].map != pair[1].map);
        let left: Vec<_> = left.map(|pair| pair[0]).collect();
        self.gold = left.iter().map(|gate| gate.gold).sum();
        self.items = left
            .iter()
            .map(|gate| gate.item)
            .filter(|&item| item > 0)
            .collect();
        self.age = f32::MAX;
    }

    fn list(roads: &Roads, map: u32) -> Vec<&(u32, String)> {
        let list = roads.list.iter();
        list.filter(|(id, _)| id / 1_000_000 == map / 1_000_000)
            .collect()
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        run: &mut Run,
        (map, tables, texts): (u32, &Tables, &Texts),
    ) -> Option<Deed> {
        if window != WINDOW {
            desktop.close(window);
            if control != OK {
                // That a way that nobody goes is forgotten is a guess.
                *run = Run::default();
            }
            return (control == OK).then_some(Deed::Go);
        }
        let list = Self::list(&tables.lore.roads, map);
        let pages = list.len().div_ceil(PAGE).max(1);
        match control {
            CLOSE | CANCEL => desktop.close(WINDOW),
            PREVIOUS => self.page = (self.page + pages - 1) % pages,
            NEXT => self.page = (self.page + 1) % pages,
            START => {
                let name = texts.map(run.to);
                return Some(Deed::Ask(ROUTE_BOX, "GAME_ROUTESEARCH_WORLD_CONFIRM", name));
            }
            BAR => {}
            NOWHERE => return Some(Deed::Line(NOT_HERE)),
            place if place >= PLACES => {
                let number = u32::from(place - PLACES);
                let map = (map / 1_000_000 * 1000 + number) * 1000;
                return Some(tables.lore.roads.choose(map, MAPS, false));
            }
            row => {
                let row = self.page * PAGE + usize::from(row.saturating_sub(ROWS));
                return list.get(row).map(|(map, _)| Deed::Route(*map, false));
            }
        }
        None
    }

    /// `picture`: of the world, `light`: how much of the target shows.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        run: &Run,
        place: &Place,
        here: &Here,
        (speed, race, dt): (f32, u32, f32),
        (picture, light): (Option<TextureId>, u32),
        desktop: &mut Desktop,
        (tables, texts): (&Tables, &Texts),
        painter: &Painter,
    ) {
        if std::mem::take(&mut self.opens) {
            desktop.open(Window {
                id: WINDOW,
                // Its title is above it: at the place of the original, 0, nobody could reach that.
                at: (0, 17),
                size: (512, 512),
                title: Some(texts.get("GAME_AUTORUNWND_TITLE").to_owned()),
                ..Default::default()
            });
        }
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        let (roads, atlas) = (&tables.lore.roads, &tables.atlas);
        let world = here.map / 1_000_000 % 10;
        let first = window
            .scrolled(BAR)
            .min(self.maps.len().saturating_sub(VIEW));
        let mut art = Vec::new();
        let mut controls = vec![crate::stock::cross(512)];

        if let Some(picture) = picture {
            art.push(Art::Picture(
                picture,
                [2, 40, 262, 300],
                [0, 0, 520, 520],
                u32::MAX,
            ));
        }
        controls.push(spot(NOWHERE, [2, 40, 262, 300], String::new()));
        for ((x, y), number) in atlas.all(world) {
            let (x, y) = (13 + x / 2, 51 + y / 2);
            let rect = [x, y, x + 22, y + 22];
            controls.push(spot(PLACES + number as u16, rect, String::new()));
        }
        let at = |map: u32| atlas.place(atlas.known(map), world).map(square);
        let to = |(x, y): Cell| (13 + 22 * x, 51 + 22 * y);
        let front = run.route.front().and_then(|id| roads.gates.get(id));
        let now = front.and_then(|gate| self.maps.iter().position(|&map| map == gate.map));
        let points: Vec<Cell> = self.maps.iter().filter_map(|&map| at(map)).collect();
        let line = squares(&points);
        for (i, &(cell, stretch)) in line.iter().enumerate() {
            let sprite = match (i.checked_sub(1), line.get(i + 1)) {
                (_, None) => Sprite(Sheet::Part36, [23, 23, 23, 23]),
                (None, _) => Sprite(Sheet::Part36, [0, 23, 23, 23]),
                (Some(before), Some((after, _))) => {
                    let open = side(cell, line[before].0) | side(cell, *after);
                    piece(open, now.is_some_and(|now| stretch < now))
                }
            };
            let (x, y) = to(cell);
            art.push(Art::Stretch(sprite, [x, y, x + 22, y + 22]));
        }
        if let Some(cell) = run.target().and_then(at) {
            let (x, y) = to(cell);
            art.push(Art::Fill([x, y, x + 22, y + 22], light | 0xFF_0000));
        }
        if let Some((x, y)) = atlas.place(here.map, world) {
            let part = |tile: i32| ((tile + 1) as f32 * 0.085_910_65 + 0.5) as i32;
            // The corner is half of its size away, as on the map of the world.
            let at = (
                (x + 16) / 2 + part(here.cell.0) + 2 - 13,
                (y + 36) / 2 + part(here.cell.1) + 40 - 11 - 13,
            );
            let turn = (here.degrees as f32).to_radians();
            art.push(Art::Turned(
                Sprite(Sheet::Frames, [0, 149, 26, 26]),
                at,
                turn,
            ));
        }

        let list = Self::list(roads, here.map);
        let pages = list.len().div_ceil(PAGE).max(1);
        let mut put = |font, at, text: &str| {
            art.push(Art::Text(font, at, text.to_owned(), BROWN, false));
        };
        let rows = list.iter().skip(self.page * PAGE).take(PAGE);
        let mut frames = Vec::new();
        for (i, (map, name)) in rows.enumerate() {
            let y = 310 + 16 * i as i32;
            put(Font::Usual, (13, y + 1), name);
            controls.push(spot(ROWS + i as u16, [11, y, 251, y + 16], String::new()));
            if *map == here.map {
                frames.push([11, y, 251, y + 16]);
            }
        }
        put(Font::Small, (198, 489), &format!("/ {pages}"));
        art.push(Art::Dark([171, 485, 194, 501]));
        let (page, own) = ((self.page + 1).to_string(), [171, 485, 24, 12]);
        art.push(text(painter, own, Font::Small, page, u32::MAX, At::Middle));
        art.push(Art::Light([268, 60, 482, 320]));
        art.push(Art::Light([268, 368, 482, 448]));
        let mut middle = |font, y: i32, h: i32, line: &str| {
            let place = [270, y, 210, h];
            art.push(text(painter, place, font, line, BROWN, At::Middle));
        };
        let tab = texts.get("GAME_AUTORUNWND_ROUTE");
        middle(Font::Usual, 30, 16, tab);
        let tab = texts.get("GAME_AUTORUNWND_ITEM");
        middle(Font::Usual, 336, 16, tab);
        if self.maps.is_empty() {
            let none = texts.get("GAME_AUTORUNWND_ROUTE_NONE");
            middle(Font::Usual, 186, 16, none);
        }
        for (i, map) in self.maps.iter().enumerate().skip(first).take(VIEW) {
            let y = 62 + 32 * (i - first) as i32;
            let name = texts.map(*map);
            middle(Font::Small, y, 14, &name);
            if i + 1 < self.maps.len() {
                let arrow = texts.get("GAME_AUTORUNWND_ROUTE_ARROW");
                middle(Font::Small, y + 18, 14, arrow);
            }
            if Some(i) == now {
                frames.push([268, y - 2, 482, y + 16]);
            }
        }
        let gold = fill(texts.get("GAME_AUTORUNWND_GOLD"), &[&self.gold.to_string()]);
        let gold = (self.gold > 0).then_some(gold);
        let items = self
            .items
            .iter()
            .filter(|&&item| item != FOR_DEM || race == DEM);
        let items = items.filter_map(|item| Some(tables.items.get(item)?.name.clone()));
        let needed: Vec<String> = gold.into_iter().chain(items).take(4).collect();
        if needed.is_empty() {
            let none = texts.get("GAME_AUTORUNWND_ITEM_NONE");
            middle(Font::Usual, 400, 14, none);
        }
        for (i, line) in needed.iter().enumerate() {
            middle(Font::Small, 372 + 16 * i as i32, 14, line);
        }
        self.age += dt;
        if self.age > 0.5 {
            (self.age, self.seconds) = (0.0, run.seconds(place, speed));
        }
        let time = match self.maps.is_empty() {
            true => texts.get("GAME_AUTORUNWND_TIME_NONE").to_owned(),
            false => {
                let two = |n: i32| format!("{n:02}");
                let time = texts.get("GAME_AUTORUNWND_TIME").replace("%02d", "%d");
                fill(&time, &[&two(self.seconds / 60), &two(self.seconds % 60)])
            }
        };
        middle(Font::Usual, 460, 14, &time);
        for [left, top, right, bottom] in frames {
            let sides = [
                [left, top, right, top + 1],
                [left, bottom - 1, right, bottom],
                [left, top, left + 1, bottom],
                [right - 1, top, right, bottom],
            ];
            art.extend(sides.map(|side| Art::Fill(side, RED)));
        }
        let line = |u| Sprite(Sheet::Frames, [u, 84, 16, 16]);
        art.push(Art::Stretch(line(16), [1, 40, 260, 56]));
        art.push(Art::Stretch(line(16), [1, 300, 260, 316]));
        art.push(Art::Stretch(line(32), [260, 16, 276, 510]));
        window.art = art;

        // The look of a pressed one is in another sheet, so it looks as under the mouse.
        let turn = |id, x, u| {
            let button = Control::button(id, [x, 485, 16, 16], Sheet::Part23, (u, 240));
            button.looks([0, 40, 0, 40, 0])
        };
        controls.extend([
            turn(PREVIOUS, 147, 0),
            turn(NEXT, 235, 32),
            Control {
                id: BAR,
                rect: [488, 56, 503, 322],
                kind: Kind::Scroll {
                    rows: self.maps.len(),
                    view: VIEW,
                    first,
                },
            },
            Control::button(START, [440, 480, 56, 16], Sheet::Buttons, (0, 0))
                .when(run.target().is_some() && !run.on()),
        ]);
        window.controls = controls;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenery::Land;
    use std::path::Path;

    #[test]
    fn a_run_from_map_to_map() {
        let data = Path::new("../../data");
        let tables = Tables::open(data).unwrap();
        let lands = [10_023_000, 10_023_100].map(|id| (id, Land::load(data, id).unwrap()));
        let mut run = Run::default();
        // Walks as far as it is told, and warps to the first gate of the next map.
        let mut own = (127, 140);
        let mut far = 0.0;
        for (i, (map, land)) in lands.iter().enumerate() {
            let ways = Ways::new(&land.map, &land.nodes, [].into_iter());
            let place = |own| Place {
                ways: &ways,
                land: &land.map,
                roads: &tables.lore.roads,
                atlas: &tables.atlas,
                map: *map,
                own,
            };
            let mut orders = match i {
                0 => {
                    run.find(&place(own), 10_025_000).unwrap();
                    assert_eq!(run.target(), Some(10_025_000));
                    run.begin(&place(own))
                }
                _ => {
                    run.leave();
                    own = (224, 127);
                    run.update(&place(own), None)
                }
            };
            assert_eq!(orders.first() == Some(&Order::Effect(BEGINS)), i == 0);
            while let Some(Order::Walk(cell)) = orders.pop() {
                far += distance(own, cell);
                // On the way nothing happens.
                assert_eq!(run.update(&place(own), Some(cell)), []);
                own = cell;
                orders = run.update(&place(own), None);
            }
            assert!(run.waits);
            let event = land.map.cell(own).unwrap().event;
            assert_eq!(event, [10_000_004, 10_000_000][i]);
        }
        assert!((120.0..160.0).contains(&far), "{far}");
        // Somebody else sends the player away.
        let stopped = [Order::Effect(STOPS), Order::Line("GAME_ROUTESEARCH_STOP")];
        let (map, land) = &lands[1];
        let ways = Ways::new(&land.map, &land.nodes, [].into_iter());
        let place = Place {
            ways: &ways,
            land: &land.map,
            roads: &tables.lore.roads,
            atlas: &tables.atlas,
            map: *map,
            own,
        };
        assert_eq!(run.update(&place, Some((5, 5))), stopped);
        assert!(!run.active());
    }

    #[test]
    fn the_line_on_the_map() {
        let line = squares(&[(1, 1), (3, 1), (3, 0)]);
        assert_eq!(line, [((1, 1), 0), ((2, 1), 0), ((3, 1), 1), ((3, 0), 1)]);
        // Open to the left and to the top.
        assert_eq!(side((3, 1), (2, 1)) | side((3, 1), (3, 0)), 9);
        assert_eq!(piece(9, false), Sprite(Sheet::Part36, [161, 0, 23, 23]));
        assert_eq!(squares(&[]), []);
    }
}
