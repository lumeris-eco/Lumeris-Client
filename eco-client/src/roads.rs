//! Ways: from place to place in a map, and from map to map.
//!
//! From eco.exe: a cell that is clear `0x8959e0`, a clear line `0x896320`, the nearest point `0x895f80`, ways in a map `0x896800` and
//! `0x897cd0`, gates `0x895c30`, a gate near a cell `0x8961f0`, ways between maps `0x896a20`, `0x898330` and `0x896fe0`, a way to
//! another part of the same map `0x897140`.

use crate::journey::Deed;
use crate::look::{cell, number};
use crate::world_map::Atlas;
use eco_assets::archive::Archive;
use eco_assets::map::Map;
use eco_assets::node::Node;
use eco_assets::table::parse_table;
use std::collections::{BTreeMap, VecDeque};
use std::io::Result;
use std::ops::RangeInclusive;

type Cell = (i32, i32);

/// Events that lead to another map.
const WARPS: RangeInclusive<i32> = 10_000_000..=10_999_999;
/// Any event is one too many.
const NONE: i32 = -1;

pub const NOT_FOUND: &str = "GAME_ROUTESEARCH_ERROR0";
pub const NOT_HERE: &str = "GAME_ROUTESEARCH_ERROR1";
pub const SAME_MAP: &str = "GAME_ROUTESEARCH_ERROR2";
pub const NO_WAYS: &str = "GAME_ROUTESEARCH_ERROR3";
pub const OTHER_WORLD: &str = "GAME_ROUTESEARCH_ERROR4";

/// A way out of a map, known by its event or its NPC.
pub struct Gate {
    pub map: u32,
    pub gold: u32,
    pub item: u32,
    /// Where it leads, for nothing, and the gates of the same map with what it takes to get there.
    next: Vec<(i32, i32)>,
}

/// The map that stands for another one.
struct Part {
    whole: u32,
    /// It is the same map for somebody who walks there.
    same: bool,
}

/// The tables.
#[derive(Default)]
pub struct Roads {
    pub gates: BTreeMap<i32, Gate>,
    parts: BTreeMap<u32, Part>,
    /// The maps to choose from.
    pub list: Vec<(u32, String)>,
    /// What lies in one place of the map of the world.
    several: BTreeMap<u32, Vec<(u32, String)>>,
}

impl Roads {
    pub fn open(archive: &mut Archive) -> Result<Self> {
        let mut table = |name: &str| {
            let bytes = archive.read(name)?.unwrap_or_default();
            Ok::<_, std::io::Error>(parse_table(&bytes))
        };
        let mut roads = Self::default();
        for r in table("worldmap_node.csv")? {
            let part = |i| cell(&r, i).parse().unwrap_or(0);
            let around = (5..21).step_by(2).map(|i| (part(i), part(i + 1)));
            let next = [(part(4), 0)].into_iter().chain(around);
            let gate = Gate {
                map: number(&r, 1),
                gold: number(&r, 2),
                item: number(&r, 3),
                next: next.filter(|(id, _)| *id > 0).collect(),
            };
            roads.gates.insert(part(0), gate);
        }
        for r in table("autorun_submap.csv")? {
            let part = Part {
                whole: number(&r, 1),
                same: number(&r, 2) != 0,
            };
            roads.parts.insert(number(&r, 0), part);
        }
        for r in table("mapname_autorun.csv")? {
            if number(&r, 1) == 1 {
                roads.list.push((number(&r, 0), cell(&r, 2).to_owned()));
            }
        }
        for r in table("mapname_overlap.csv")? {
            let maps = r[1.min(r.len())..].chunks_exact(2);
            let maps = maps.map(|pair| (number(pair, 0), pair[1].clone()));
            let maps = maps.filter(|(map, _)| *map > 0).collect();
            roads.several.insert(number(&r, 0), maps);
        }
        Ok(roads)
    }

    /// `0x895960`
    pub fn leads_to(&self, map: u32) -> bool {
        map > 0 && self.gates.values().any(|g| g.map == map)
    }

    /// The map to walk to for a map, and whether one gets to every place of it that way.
    pub fn whole(&self, map: u32) -> (u32, bool) {
        let part = self.parts.get(&map);
        match part {
            _ if self.leads_to(map) => (map, true),
            Some(part) => (part.whole, part.same),
            None => (0, false),
        }
    }

    /// The maps in a place of the map of the world: none if there is only the one that it is known by.
    fn several(&self, place: u32) -> &[(u32, String)] {
        self.several.get(&place).map_or(&[], |maps| maps)
    }

    /// To a place of the map of the world, or a menu with this number if several maps lie there (`0x64e340`, `0x78ddf0`).
    pub fn choose(&self, place: u32, menu: u16, asks: bool) -> Deed {
        match self.several(place) {
            [] => Deed::Route(place, asks),
            [(map, _)] => Deed::Route(*map, asks),
            maps => {
                let rows = maps.iter().map(|(map, name)| (name.clone(), *map));
                Deed::Menu(menu, rows.collect())
            }
        }
    }

    /// What lies between two maps, by the gates, and what it costs.
    pub fn route(
        &self,
        ways: &Ways,
        (map, own): (u32, Cell),
        to: u32,
        atlas: &Atlas,
    ) -> std::result::Result<(VecDeque<i32>, i32), &'static str> {
        if map == to {
            return Err(SAME_MAP);
        }
        if walks(to) && to / 1_000_000 % 10 != map / 1_000_000 % 10 {
            return Err(OTHER_WORLD);
        }
        let here = ways.gates.iter();
        let mut starts: Vec<_> = here
            .clone()
            .filter(|(id, ..)| self.gates.get(id).is_some_and(|g| g.map == map))
            .collect();
        if starts.is_empty() {
            starts = here
                .filter(|(id, ..)| self.gates.contains_key(id))
                .collect();
        }
        let starts = starts.into_iter().filter_map(|&(id, at, _)| {
            let (_, cost) = ways.inside(own, at, true).ok()?;
            Some((id, cost))
        });
        let goal = |id| self.gates.get(&id).is_some_and(|g| g.map == to);
        let found = self.between(starts.collect(), goal, map, to, atlas);
        match found {
            Some((route, _)) if route.len() == 1 => Err(SAME_MAP),
            other => other.ok_or(NOT_FOUND),
        }
    }

    /// Through other maps to a part of the same map that is cut off.
    fn detour(
        &self,
        ways: &Ways,
        (map, own): (u32, Cell),
        to: Cell,
        atlas: &Atlas,
    ) -> Option<VecDeque<i32>> {
        let known = ways.gates.iter();
        let known = known.filter(|(id, ..)| self.gates.contains_key(id));
        let reach = |from| {
            let there = known.clone().filter_map(move |&(id, at, _)| {
                let (_, cost) = ways.inside(from, at, true).ok()?;
                Some((id, cost))
            });
            there.collect::<Vec<_>>()
        };
        let mut goals = reach(to);
        for i in 0..goals.len() {
            let gate = &self.gates[&goals[i].0];
            for &(id, cost) in &gate.next {
                let same = self.gates.get(&id).is_some_and(|g| g.map == gate.map);
                if same && !goals.iter().any(|(other, _)| *other == id) {
                    goals.push((id, goals[i].1 + cost));
                }
            }
        }
        let goal = |id| goals.iter().any(|(other, _)| *other == id);
        let (route, _) = self.between(reach(own), goal, map, map, atlas)?;
        Some(route)
    }

    fn between(
        &self,
        starts: Vec<(i32, i32)>,
        goal: impl Fn(i32) -> bool,
        map: u32,
        to: u32,
        atlas: &Atlas,
    ) -> Option<(VecDeque<i32>, i32)> {
        let world = map / 1_000_000 % 10;
        let next = |id| {
            let ways = match id {
                START => Some(&starts),
                id => self.gates.get(&id).map(|gate| &gate.next),
            };
            let ways = ways.into_iter().flatten();
            ways.map(|&(id, cost)| (id, if cost < 1 { 50 } else { cost } as f32))
        };
        let end = atlas.spot(to, world);
        // From the map that it leaves, not from the one that it comes to.
        let guess = |from: i32, _| {
            let at = self.gates.get(&from).map_or(map, |gate| gate.map);
            let (Some(a), Some(b)) = (atlas.spot(at, world), end) else {
                // It adds to the largest number there is, which makes it the smallest.
                return i32::MIN as f32;
            };
            (distance(a, b) as i32 * 10) as f32
        };
        let (mut route, cost) = search(START, next, guess, goal)?;
        route.pop_front();
        // What the one before leads to as well.
        let mut i = 1;
        while i + 1 < route.len() {
            let before = self.gates.get(&route[i - 1]);
            match before.is_some_and(|g| g.next.iter().any(|(id, _)| *id == route[i + 1])) {
                true => drop(route.remove(i)),
                false => i += 1,
            }
        }
        Some((route, cost as i32))
    }

    /// Whether two gates are in the same map with a way between them.
    pub fn linked(&self, from: i32, to: i32) -> bool {
        let (Some(a), Some(b)) = (self.gates.get(&from), self.gates.get(&to)) else {
            return false;
        };
        a.map == b.map && a.next.iter().any(|&(id, cost)| id == to && cost > 0)
    }

    /// What the gates after the first cost (`0x8958d0`).
    pub fn rest(&self, route: &VecDeque<i32>) -> i32 {
        let pairs = route.iter().zip(route.iter().skip(1));
        let cost = pairs.map(|(from, to)| {
            let next = self.gates.get(from).map_or(&[][..], |gate| &gate.next);
            let cost = next.iter().find(|(id, _)| id == to).map_or(0, |way| way.1);
            if cost < 1 { 50 } else { cost }
        });
        cost.sum()
    }
}

/// Maps with weather, where one can walk on one's own (kind 1 of `0x8a7a20`).
pub fn walks(map: u32) -> bool {
    map / 10_000_000 == 1
}

pub fn distance(a: Cell, b: Cell) -> f32 {
    (((a.0 - b.0).pow(2) + (a.1 - b.1).pow(2)) as f32).sqrt()
}

/// Where the search between maps begins, which is no gate.
const START: i32 = -1;

/// The way from `start` to the first goal that comes into sight, with both ends, and what it costs.
fn search<N: Iterator<Item = (i32, f32)>>(
    start: i32,
    next: impl Fn(i32) -> N,
    guess: impl Fn(i32, i32) -> f32,
    goal: impl Fn(i32) -> bool,
) -> Option<(VecDeque<i32>, f32)> {
    // From where, what it took, and what it will take at least.
    let mut open: BTreeMap<i32, (i32, f32, f32)> = BTreeMap::new();
    let mut done = BTreeMap::from([(start, (start, 0.0, 0.0))]);
    let mut now = start;
    loop {
        let (_, so_far, _) = done[&now];
        for (to, cost) in next(now) {
            let cost = so_far + cost;
            if goal(to) {
                let mut way = VecDeque::from([now, to]);
                while way[0] != start {
                    // One that was found again on a shorter way waits in the other list.
                    let from = done.get(&way[0]).or(open.get(&way[0]))?;
                    way.push_front(from.0);
                }
                return Some((way, cost));
            }
            let worse = |old: &(i32, f32, f32)| old.1 <= cost;
            if open.get(&to).is_some_and(worse) || done.get(&to).is_some_and(worse) {
                continue;
            }
            done.remove(&to);
            open.insert(to, (now, cost, cost + guess(now, to)));
        }
        // Of several the last one.
        let best = open.iter().rev().min_by(|a, b| a.1.2.total_cmp(&b.1.2));
        now = *best?.0;
        done.insert(now, open.remove(&now)?);
    }
}

/// A map to find a way in.
pub struct Ways<'a> {
    map: &'a Map,
    nodes: BTreeMap<i32, &'a Node>,
    /// The ways out, with their first cells, and whether it is an NPC.
    pub gates: Vec<(i32, Cell, bool)>,
}

impl<'a> Ways<'a> {
    /// `npcs`: those of this map.
    pub fn new(map: &'a Map, nodes: &'a [Node], npcs: impl Iterator<Item = (u32, Cell)>) -> Self {
        // The original has events and NPCs in one list, row by row. The order makes no difference.
        let mut gates: Vec<(i32, Cell, bool)> = Vec::new();
        for y in 0..map.height {
            for x in 0..map.width {
                let event = map.cell((x, y)).map_or(0, |c| c.event);
                if WARPS.contains(&event) && !gates.iter().any(|g| g.0 == event) {
                    gates.push((event, (x, y), false));
                }
            }
        }
        gates.extend(npcs.map(|(id, at)| (id as i32, at, true)));
        let nodes = nodes.iter().filter(|n| map.cell(n.cell).is_some());
        let nodes = nodes.map(|n| (n.id, n)).collect();
        Self { map, nodes, gates }
    }

    pub fn known(&self) -> bool {
        !self.nodes.is_empty()
    }

    pub fn node(&self, id: i32) -> Option<&Node> {
        self.nodes.get(&id).copied()
    }

    /// The first event on or around a cell that one can stand on.
    pub fn event(&self, at: Cell) -> i32 {
        if !self.map.stand(at, true) {
            return NONE;
        }
        self.around(at).find(|&e| e != 1).unwrap_or(NONE)
    }

    fn around(&self, (x, y): Cell) -> impl Iterator<Item = i32> {
        let cells = (x - 1..=x + 1).flat_map(move |x| (y - 1..=y + 1).map(move |y| (x, y)));
        let events = cells.filter_map(|at| self.map.cell(at).map(|c| c.event));
        events.filter(|&event| event != 0)
    }

    /// Nothing happens there, but for the event that is `allowed`.
    fn clear(&self, at: Cell, allowed: i32) -> bool {
        self.map.stand(at, true)
            && (allowed == 0 || self.around(at).all(|e| allowed > 0 && e == allowed))
    }

    /// Without `whole` the last cells before the end do not matter. `easy`: neither do those beside the line.
    fn line(&self, from: Cell, to: Cell, allowed: i32, whole: bool, easy: bool) -> bool {
        let (dx, dy) = ((to.0 - from.0).abs(), (to.1 - from.1).abs());
        let (sx, sy) = (
            if from.0 < to.0 { 1 } else { -1 },
            if from.1 < to.1 { 1 } else { -1 },
        );
        let steep = dx < dy;
        let (long, short) = if steep { (dy, dx) } else { (dx, dy) };
        let (mut at, mut rest) = (from, -long);
        for i in 0..=long {
            if !whole && (at.0 - to.0).abs() < 3 && (at.1 - to.1).abs() < 3 {
                return true;
            }
            let beside = |n: i32| match steep {
                true => (at.0 + n * sx, at.1),
                false => (at.0, at.1 + n * sy),
            };
            let (now, first, last) = match steep {
                true => (at.0, from.0, to.0),
                false => (at.1, from.1, to.1),
            };
            // The second test is with the width of the line in both cases.
            let closed = !self.clear(at, allowed)
                || !easy && i != 0 && now != last && !self.clear(beside(1), allowed)
                || !easy && i != dx && now != first && !self.clear(beside(-1), allowed);
            if closed {
                return false;
            }
            rest += 2 * short;
            if rest >= 0 {
                at = beside(1);
                rest -= 2 * long;
            }
            if steep {
                at.1 += sy;
            } else {
                at.0 += sx;
            }
        }
        true
    }

    /// `snap`: one has to get to the cell itself, not only near it.
    fn nearest(&self, to: Cell, snap: bool, allowed: i32) -> Option<&Node> {
        for easy in [false, true] {
            let mut best: Option<(f32, &Node)> = None;
            for &node in self.nodes.values() {
                let away = distance(node.cell, to);
                if best.is_none_or(|(least, _)| away < least)
                    && self.line(node.cell, to, allowed, snap, easy)
                {
                    best = Some((away, node));
                }
            }
            if let Some((_, node)) = best {
                return Some(node);
            }
        }
        let ring = (-3..=3).flat_map(|x: i32| (-3..=3).map(move |y: i32| (x, y)));
        let ring = ring.filter(|(x, y)| !snap && (x.abs() == 3 || y.abs() == 3));
        let mut ring = ring.map(|(x, y)| (to.0 + x, to.1 + y));
        ring.find_map(|at| {
            let node = self
                .clear(at, allowed)
                .then(|| self.nearest(at, true, allowed));
            node.flatten()
        })
    }

    /// The points to go along, and how long that is.
    fn inside(
        &self,
        own: Cell,
        to: Cell,
        snap: bool,
    ) -> std::result::Result<(VecDeque<i32>, i32), &'static str> {
        let start = self.nearest(own, true, self.event(own));
        let end = self.nearest(to, snap, self.event(to));
        let (Some(start), Some(end)) = (start, end) else {
            return Err(NOT_HERE);
        };
        if start.id == end.id {
            return Ok(([start.id].into(), 0));
        }
        let cell = |id| self.node(id).map(|n| n.cell);
        let away = |a, b| match (cell(a), cell(b)) {
            (Some(a), Some(b)) => distance(a, b),
            _ => f32::MAX,
        };
        let next = |id| {
            let next = self.node(id).map_or(&[][..], |n| &n.next);
            next.iter().map(move |&to| (to, away(id, to)))
        };
        let guess = |_, at| away(at, end.id);
        let (way, cost) = search(start.id, next, guess, |id| id == end.id).ok_or(NOT_FOUND)?;
        let ends = distance(start.cell, own) as i32 + distance(end.cell, to) as i32;
        Ok((way, cost as i32 + ends))
    }

    /// The points to go along to a cell of this map; or the gates, if only other maps lead there.
    pub fn to_cell(
        &self,
        roads: &Roads,
        (map, own): (u32, Cell),
        to: Cell,
        snap: bool,
        atlas: &Atlas,
    ) -> std::result::Result<Way, &'static str> {
        if !self.known() {
            return Err(NO_WAYS);
        }
        if self.map.cell(to).is_none() {
            return Err(NOT_HERE);
        }
        match self.inside(own, to, snap) {
            Ok((way, _)) => Ok(Way::Inside(way)),
            Err(NOT_HERE) => Err(NOT_HERE),
            Err(_) => {
                let route = roads.detour(self, (map, own), to, atlas);
                route.map(Way::Around).ok_or(NOT_FOUND)
            }
        }
    }

    /// Drops points that one need not go to (`0x539a00`). `after`: where the way ends.
    pub fn shorten(&self, own: Cell, way: &mut VecDeque<i32>, after: Cell) {
        let event = self.event(own);
        if event > 0 && event == self.event(after) {
            return;
        }
        let cell = |way: &VecDeque<i32>, i: usize| {
            let id = way.get(i)?;
            self.node(*id).map(|n| n.cell)
        };
        while let (Some(first), Some(second)) = (cell(way, 0), cell(way, 1)) {
            let around = distance(own, first) + distance(first, second);
            if distance(own, second) >= around || !self.line(own, second, NONE, true, false) {
                break;
            }
            way.pop_front();
        }
        let Some(first) = cell(way, 0) else { return };
        let event = self.map.cell(after).map_or(0, |c| c.event);
        let allowed = if WARPS.contains(&event) { event } else { NONE };
        if distance(own, after) < distance(own, first) + distance(first, after)
            && self.line(own, after, allowed, allowed > 0, false)
        {
            way.clear();
        }
    }

    /// The first cell within 3 that leads out of the map, else the cell itself.
    pub fn snapped(&self, (x, y): Cell) -> Cell {
        let cells = (x - 3..=x + 3).flat_map(|x| (y - 3..=y + 3).map(move |y| (x, y)));
        let leads = |at: &Cell| self.map.cell(*at).is_some_and(|c| WARPS.contains(&c.event));
        cells.into_iter().find(leads).unwrap_or((x, y))
    }

    /// How far it still is to the last of the points (`0x53a240`).
    pub fn length(&self, own: Cell, way: &VecDeque<i32>) -> f32 {
        let mut at = own;
        let nodes = way.iter().filter_map(|&id| self.node(id));
        nodes
            .map(|n| distance(std::mem::replace(&mut at, n.cell), n.cell))
            .sum()
    }
}

pub enum Way {
    Inside(VecDeque<i32>),
    Around(VecDeque<i32>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Tables;
    use crate::scenery::Land;
    use std::path::Path;

    #[test]
    fn a_shorter_way_to_a_point_that_was_left() {
        let next = |id| match id {
            0 => vec![(2, 10.0), (3, 1.0)],
            2 => vec![(4, 1.0)],
            3 => vec![(2, 1.0)],
            _ => vec![(5, 1.0)],
        };
        // 2 is found again over 3, and waits while 4 gets to the end.
        let guess = |from, to| match (from, to) {
            (0, 3) => 15.0,
            (2, 4) => 8.0,
            (3, 2) => 100.0,
            _ => 0.0,
        };
        let (way, _) = search(0, |id| next(id).into_iter(), guess, |id| id == 5).unwrap();
        assert_eq!(way, [0, 3, 2, 4, 5]);
    }

    #[test]
    fn ways_in_a_map_and_between_maps() {
        let data = Path::new("../../data");
        let tables = Tables::open(data).unwrap();
        let (roads, atlas) = (&tables.lore.roads, &tables.atlas);
        let (map, own) = (10_023_000, (127, 140));
        let land = Land::load(data, map).unwrap();
        let ways = Ways::new(&land.map, &land.nodes, [].into_iter());
        let route = |to| roads.route(&ways, (map, own), to, atlas);
        // Out of the town over the bridge.
        let (gates, cost) = route(10_025_000).unwrap();
        assert_eq!(gates, [10_000_004, 10_000_003, 10_000_000, 10_000_160]);
        assert_eq!(cost, 232);
        // 30 over the bridge, and 50 each for the two warps.
        assert_eq!(roads.rest(&gates), 130);
        assert!(!roads.linked(gates[0], gates[1]) && roads.linked(gates[1], gates[2]));
        assert_eq!(route(map), Err(SAME_MAP));
        assert_eq!(route(11_023_000), Err(OTHER_WORLD));
        // A copy of a map leads where the first one does.
        assert_eq!(roads.whole(10_018_104), (10_018_000, true));
        assert_eq!(roads.whole(map), (map, true));

        // Every step is one that can be walked.
        let to = (219, 127);
        let Ok(Way::Inside(mut way)) = ways.to_cell(roads, (map, own), to, true, atlas) else {
            panic!("no way");
        };
        let whole = way.len();
        ways.shorten(own, &mut way, to);
        assert!(way.len() < whole);
        assert_eq!(ways.snapped((217, 126)), (219, 127));
        assert_eq!(
            ways.to_cell(roads, (map, own), (0, 0), true, atlas).err(),
            Some(NOT_HERE)
        );
    }
}
