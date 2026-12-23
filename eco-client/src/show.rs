//! What starts effects in a map, besides blows and skills: the map itself, the server, models, and the mouse.
//!
//! From eco.exe: effects of the map `0x89bd30` and `0x89bed0`, of the server `0x885780` and `0x97bb60`, zones
//! `0x8a70e0` and `0x8a6ec0`, levels `0x85ce70`, jumps `0x902b40`, effects of models `0x940390`, the mark of a click
//! `0x91d040`, `0x91eec0` and `0x91c990`, on whom the player has selected `0x91d0e0`, `0x91f6e0` and `0x91c9b0`, what skills
//! leave on the ground `0x8c3540`, `0x8c3870`, `0x8c3780` and `0x8c3360`, states `0x905ee0`, `0x8fbd30` and `0x8e6c70`.

use crate::effect::{CURSOR, Effects, GENERAL, MODEL, MOTION, SKILL, Start, World};
use eco_assets::map::Map;
use eco_assets::ssp::Skill;
use eco_protocol::effect::Effect;
use glam::Vec3;
use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

const MARK: u32 = 9921;
/// At the feet and around the body of whom the player has selected.
const SELECTED: [u32; 2] = [9922, 9904];
/// Someone changes its form (`0x8e8c90`).
pub const FORM: u32 = 8015;
/// Only of characters (`0x8fe690`).
const PERSONAL: u32 = 4555;

/// What goes on around somebody in a state: word, bit and effect (`0xcd5620`).
/// TODO: without bit 26 of word 8 and what differs on maps of kind 0x11, add them with those pages and maps.
#[rustfmt::skip]
const STATES: [(usize, u32, u32); 45] = [
    (0, 0, 6006), (0, 1, 6004), (0, 2, 6003), (0, 3, 6005), (0, 4, 6002), (0, 5, 6000), (0, 6, 6001), (0, 7, 6026),
    (0, 8, 6003), (0, 23, PERSONAL), (1, 0, 6017), (1, 6, 6031), (1, 7, 6027), (1, 9, 6012), (1, 10, 6007), (1, 16, 6006),
    (5, 0, 6029), (5, 1, 6032), (5, 4, 6030), (5, 14, 6033), (5, 30, 6014), (7, 12, 4279), (7, 13, 4280), (7, 24, 4305),
    (7, 25, 4280), (7, 31, 4300), (8, 0, 4307), (8, 1, 4280), (8, 10, 4364), (8, 17, 4404), (8, 19, 4280), (8, 24, 7939),
    (8, 25, 7040), (9, 0, 5387), (9, 2, 5401), (9, 3, 6045), (9, 4, 4404), (9, 5, 4280), (9, 6, 4468), (9, 22, 7992),
    (10, 3, 5461), (10, 7, 6050), (10, 8, 6051), (10, 16, 6045), (10, 17, 5470),
];
/// Bit 17 of word 8 keeps those of these bits away, in whatever word.
const HIDDEN: [u32; 3] = [0, 12, 24];

/// An effect that is there as long as the map.
pub struct Lasting {
    pub number: u32,
    pub at: Vec3,
    pub yaw: f32,
    pub scale: f32,
    pub flags: u32,
    /// What has to be near for it to show.
    pub middle: Vec3,
    /// However far away it is.
    pub always: bool,
}

struct Zone {
    id: u16,
    corners: [(u8, u8); 2],
    effect: u32,
    handle: Option<u32>,
}

#[derive(Default)]
pub struct Shows {
    pub effects: Effects,
    /// Of those of the map, in their order: what they were started with.
    lasting: Vec<Option<u32>>,
    /// Those of the server that go on: effect, key, and what they were started with.
    kept: Vec<(u32, u32, u32)>,
    zones: Vec<Zone>,
    /// By actor: the effect of what it wears, and what it was started with.
    glows: BTreeMap<u32, (u32, u32)>,
    mark: Option<u32>,
    /// Whom the player has selected, and what shows it.
    selected: Option<(u32, [u32; 2])>,
    units: Vec<Unit>,
    /// Of states, by actor, word and bit.
    states: BTreeMap<(u32, usize, u32), u32>,
}

/// Something that a skill has left on the ground.
struct Unit {
    id: u32,
    skill: (u16, u8),
    at: Vec3,
    /// Units in a second.
    speed: f32,
    goal: Option<Vec3>,
    /// Not all can be seen.
    handle: Option<u32>,
}

/// On which effect someone jumps (`0x902b40`).
fn jump(kind: u16) -> Option<u32> {
    match kind {
        0x0D => Some(8014),
        0x0E => Some(4011),
        0x0F => Some(4170),
        _ => None,
    }
}

impl Shows {
    /// Another map.
    pub fn leave(&mut self) {
        self.effects.clear();
        (self.lasting, self.kept, self.zones) = Default::default();
        (self.mark, self.selected) = (None, None);
        self.glows.clear();
        self.units.clear();
        self.states.clear();
    }

    /// Two may have the same number.
    pub fn appear(&mut self, id: u32, skill: &Skill, at: Vec3, speed: u16, direction: u8) {
        let number = Some(skill.effects[7]).filter(|&n| n > 0);
        let start = |number| Start {
            yaw: f32::from(direction) * FRAC_PI_4,
            ..Start::at(number, at, 0)
        };
        self.units.push(Unit {
            id,
            skill: (skill.id, skill.level),
            at,
            speed: speed.into(),
            goal: None,
            handle: number.map(|number| self.effects.start(start(number))),
        });
    }

    /// Those with this number.
    fn units(&mut self, id: u32) -> impl Iterator<Item = &mut Unit> {
        self.units.iter_mut().filter(move |unit| unit.id == id)
    }

    /// Of what skill something on the ground is, and where.
    pub fn unit(&mut self, id: u32) -> Option<((u16, u8), Vec3)> {
        self.units(id).next().map(|unit| (unit.skill, unit.at))
    }

    pub fn send(&mut self, id: u32, goal: Vec3) {
        self.units(id).for_each(|unit| unit.goal = Some(goal));
    }

    pub fn fetch(&mut self, id: u32) {
        let effects = &mut self.effects;
        self.units.retain(|unit| {
            if unit.id == id
                && let Some(handle) = unit.handle
            {
                effects.stop(handle);
            }
            unit.id != id
        });
    }

    /// What is on the ground moves on.
    fn glide(&mut self, dt: f32, map: &Map) {
        for unit in &mut self.units {
            let effect = unit.handle.and_then(|h| self.effects.place(h));
            let (Some(goal), Some((at, yaw))) = (unit.goal, effect) else {
                continue;
            };
            let way = (goal - unit.at).with_y(0.0);
            let step = way.normalize_or_zero() * unit.speed * dt;
            if way.length() < step.length() {
                (unit.at, unit.goal) = (goal, None);
            } else {
                unit.at += step;
                *yaw = (3.0 * FRAC_PI_2 - way.z.atan2(way.x)).rem_euclid(TAU);
            }
            unit.at.y = map.ground(unit.at.x, unit.at.z);
            *at = unit.at;
        }
    }

    /// Somebody's states change from `old` to `new`.
    pub fn become_so(&mut self, actor: u32, person: bool, old: &[u32; 12], new: &[u32; 12]) {
        for (word, bit, number) in STATES {
            let [before, now] = [old, new].map(|words| words[word] >> bit & 1 != 0);
            let key = (actor, word, bit);
            if !now {
                let handle = self.states.remove(&key);
                handle.into_iter().for_each(|h| self.effects.stop(h));
            } else if now
                && !before
                && (number != PERSONAL || person)
                && (new[8] & 1 << 17 == 0 || !HIDDEN.contains(&bit))
            {
                let effects = &mut self.effects;
                self.states
                    .entry(key)
                    .or_insert_with(|| effects.start(Start::on(number, actor, 0)));
            }
        }
    }

    /// Somebody looks different: only this one starts again (`0x9061d0`).
    pub fn renew(&mut self, actor: u32, person: bool, words: &[u32; 12]) {
        let mut without = *words;
        without[0] &= !(1 << 23);
        self.become_so(actor, person, words, &without);
        self.become_so(actor, person, &without, words);
    }

    /// Something from the server.
    pub fn hear(&mut self, effect: Effect) {
        match effect {
            Effect::Show {
                actor,
                effect,
                key,
                cell,
                height,
                speed,
                loud,
                looped,
                ..
            } => {
                let cell = cell.map(|(x, y)| (x.into(), y.into()));
                let on = match (actor, cell) {
                    (Some(actor), None) => Start::on(effect, actor, 0),
                    // Whoever is not there has a cell.
                    (_, cell) => Start {
                        user: actor,
                        ..Start::on_cell(effect, cell.unwrap_or_default(), 0)
                    },
                };
                let handle = self.effects.start(Start {
                    height: height.into(),
                    speed: speed as f32 * 0.1,
                    volume: f32::from(loud),
                    looped,
                    ..on
                });
                if let Some(key) = key.filter(|_| looped == Some(true)) {
                    self.kept.push((effect, key, handle));
                }
            }
            Effect::Hide { effect, key, .. } => {
                let effects = &mut self.effects;
                self.kept.retain(|&(number, own, handle)| {
                    let meant =
                        effect.is_none_or(|e| e == number) && key.is_none_or(|key| key == own);
                    if meant {
                        effects.stop(handle);
                    }
                    !meant
                });
            }
            Effect::Zone {
                id,
                corners,
                effect,
            } => {
                if self.zones.iter().all(|z| z.id != id) {
                    self.zones.push(Zone {
                        id,
                        corners,
                        effect,
                        handle: None,
                    });
                }
            }
            Effect::NoZones => {
                for zone in self.zones.drain(..) {
                    zone.handle.into_iter().for_each(|h| self.effects.stop(h));
                }
            }
            Effect::Level { actor, job } => {
                let number = if job { 9910 } else { 9905 };
                self.effects.start(Start::on(number, actor, GENERAL));
            }
        }
    }

    /// Someone is somewhere else at once.
    pub fn jump(&mut self, kind: u16, places: [Vec3; 2]) {
        if let Some(number) = jump(kind) {
            for at in places {
                self.effects.start(Start::at(number, at, GENERAL));
            }
        }
    }

    /// Those that come with the models of someone, which may be others than before: the part and the effect.
    pub fn wear(&mut self, actor: u32, worn: Vec<(Vec<u8>, u32)>) {
        self.effects.stop_of(actor, MODEL);
        for (part, number) in worn {
            self.effects.start(Start {
                part,
                ..Start::on(number, actor, MODEL)
            });
        }
    }

    /// What somebody wears has an effect of its own, 0 for none (`0x9028f0`). It goes on through another look with the same.
    pub fn glow(&mut self, actor: u32, number: u32) {
        let old = self.glows.get(&actor).copied();
        if old.map_or(0, |(old, _)| old) == number {
            return;
        }
        self.glows.remove(&actor);
        old.into_iter().for_each(|(_, h)| self.effects.stop(h));
        if number > 0 {
            let handle = self.effects.start(Start::on(number, actor, GENERAL));
            self.glows.insert(actor, (number, handle));
        }
    }

    /// Someone is gone: what a skill did to it stays (`0x900d00`).
    pub fn vanish(&mut self, actor: u32) {
        self.effects.stop_of(actor, !SKILL);
        self.glows.remove(&actor);
        let effects = &mut self.effects;
        self.states.retain(|&(of, ..), &mut handle| {
            if of == actor {
                effects.stop(handle);
            }
            of != actor
        });
    }

    /// What a motion does (`0x900480`, `0x900460`): it starts an effect, or stops all of them.
    pub fn perform(&mut self, actor: u32, effect: Option<u32>) {
        match effect {
            Some(number) => {
                self.effects.start(Start::on(number, actor, MOTION));
            }
            None => self.effects.stop_of(actor, MOTION),
        }
    }

    /// Where a click leads to; None once nobody goes there any more.
    /// TODO: a new one for each click, where the client moves the same one.
    pub fn mark(&mut self, at: Option<Vec3>) {
        let before = self.mark.take();
        before.into_iter().for_each(|h| self.effects.stop(h));
        self.mark = at.map(|at| self.effects.start(Start::at(MARK, at, CURSOR)));
    }

    /// Whom the player has selected.
    pub fn select(&mut self, target: Option<u32>) {
        if self.selected.map(|(id, _)| id) == target {
            return;
        }
        let before = self.selected.take();
        let handles = before.into_iter().flat_map(|(_, handles)| handles);
        handles.for_each(|h| self.effects.stop(h));
        self.selected = target.map(|id| {
            let start = |number| self.effects.start(Start::on(number, id, CURSOR));
            (id, SELECTED.map(start))
        });
    }

    /// The next frame. `range`: how far objects are seen.
    pub fn update(&mut self, dt: f32, world: &World, lasting: &[Lasting], range: f32) {
        // So that it is there for the first click: the client starts it with the map and hides it (`0x91d040`).
        self.effects.want(MARK);
        SELECTED.into_iter().for_each(|n| self.effects.want(n));
        self.lasting.resize(lasting.len(), None);
        for (one, handle) in lasting.iter().zip(&mut self.lasting) {
            let away = (one.middle - world.ear).with_y(0.0).length();
            match handle {
                None if one.always || away < range => {
                    *handle = Some(self.effects.start(Start {
                        yaw: one.yaw,
                        scale: one.scale,
                        ..Start::at(one.number, one.at, one.flags)
                    }));
                }
                Some(old) if !one.always && away >= range => {
                    self.effects.stop(*old);
                    *handle = None;
                }
                _ => {}
            }
        }
        for zone in &mut self.zones {
            if zone.handle.is_none_or(|h| !self.effects.runs(h)) {
                let ends = zone.corners.map(|(x, y)| world.cell((x.into(), y.into())));
                let at = ends[0].midpoint(ends[1]);
                zone.handle = Some(self.effects.start(Start::at(zone.effect, at, GENERAL)));
            }
        }
        self.glide(dt, world.map);
        self.effects.update(dt, world);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::CASTING;

    #[test]
    fn marks_follow_whom_the_player_selects() {
        let mut shows = Shows::default();
        shows.select(Some(7));
        let (_, first) = shows.selected.unwrap();
        shows.select(Some(7));
        assert_eq!(shows.selected, Some((7, first)));
        shows.select(Some(8));
        assert!(first.iter().all(|&h| !shows.effects.runs(h)));
        let (_, second) = shows.selected.unwrap();
        assert!(second.iter().all(|&h| shows.effects.runs(h)));

        shows.glow(8, 7501);
        let (_, glow) = shows.glows[&8];
        shows.glow(8, 7501);
        assert!(shows.glows[&8].1 == glow && shows.effects.runs(glow));
        shows.glow(8, 0);
        assert!(!shows.effects.runs(glow));

        // What was cast goes with whoever is gone, what a skill did to it does not.
        let cast = shows.effects.start(Start::on(1, 8, SKILL | CASTING));
        let hit = shows.effects.start(Start::on(1, 8, SKILL));
        shows.vanish(8);
        assert!(!shows.effects.runs(cast) && shows.effects.runs(hit));
        shows.select(None);
        assert!(second.iter().all(|&h| !shows.effects.runs(h)));
    }

    #[test]
    fn states_go_on_until_they_end() {
        let mut shows = Shows::default();
        let (none, mut some) = ([0; 12], [0; 12]);
        // Poison, a personal one, and one without an effect.
        (some[0], some[2]) = (1 | 1 << 23, 1);
        shows.become_so(7, false, &none, &some);
        assert_eq!(shows.states.len(), 1);
        let poison = shows.states[&(7, 0, 0)];
        shows.become_so(7, false, &some, &some);
        assert_eq!(shows.states[&(7, 0, 0)], poison);
        shows.renew(7, true, &some);
        assert!(shows.states.contains_key(&(7, 0, 23)) && shows.states[&(7, 0, 0)] == poison);
        // It possesses somebody, or its mount hides it.
        shows.renew(7, false, &some);
        assert_eq!(shows.states.len(), 1);
        shows.become_so(7, false, &some, &none);
        assert!(shows.states.is_empty() && !shows.effects.runs(poison));

        some[8] = 1 << 17;
        shows.become_so(7, true, &none, &some);
        let handles: Vec<_> = shows.states.values().copied().collect();
        assert_eq!(shows.states.len(), 2);
        assert!(shows.states.contains_key(&(7, 8, 17)) && !shows.states.contains_key(&(7, 0, 0)));
        shows.vanish(7);
        assert!(handles.iter().all(|&h| !shows.effects.runs(h)));
    }

    #[test]
    fn what_a_skill_leaves_glides() {
        let path = std::path::Path::new("../../data");
        let map = &crate::scenery::Land::load(path, 10_015_000).unwrap().map;
        let skills =
            eco_assets::ssp::parse_skills(&std::fs::read(path.join("effect/effect.ssp")).unwrap());
        let seen = skills.values().find(|s| s.effects[7] > 0).unwrap();
        let mut shows = Shows::default();
        shows.appear(5, seen, Vec3::ZERO, 100, 2);
        shows.appear(5, seen, Vec3::X * 50.0, 100, 2);
        let handles: Vec<_> = shows.units.iter().filter_map(|u| u.handle).collect();
        shows.send(5, Vec3::X * 100.0);
        shows.glide(0.6, map);
        // The second one is there, the first one still goes, to the right.
        let at = |shows: &Shows| {
            shows
                .units
                .iter()
                .map(|u| u.at.x.round())
                .collect::<Vec<_>>()
        };
        assert_eq!(at(&shows), [60.0, 100.0]);
        let (place, yaw) = shows.effects.place(handles[0]).unwrap();
        assert_eq!((place.x.round(), *yaw), (60.0, 3.0 * FRAC_PI_2));
        assert_eq!(shows.unit(5).unwrap().0, (seen.id, seen.level));
        shows.fetch(5);
        assert!(shows.unit(5).is_none() && handles.iter().all(|&h| !shows.effects.runs(h)));
    }
}
