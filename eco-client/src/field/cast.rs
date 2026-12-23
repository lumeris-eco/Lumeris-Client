//! Skills and items that are used on somebody or on a place.
//!
//! From eco.exe: using a skill `0x9200f0` and `0x915090`, its target `0x91a390` and `0x91a0b0`, that of an item `0x919d30` and
//! `0x919a00`, casting `0x8bf1a0` and `0x8c1db0`, breaking off `0x8f9a20`, what it did `0x8be930`, `0x8c1a80` and `0x8bec20`,
//! no longer choosing `0x915440`.

use super::combat::{find, someone};
use super::*;
use crate::effect::{CASTING, SKILL};
use crate::fight::{self, Aim, Casting, State as Doing, Swing, Wish, Work};
use crate::look;
use eco_assets::ssp::{self, On};
use eco_protocol::skill::{self as wire, NOBODY, NOWHERE, Skill};
use eco_protocol::world::World;
use eco_protocol::{fight as blows, item};

/// The line of sight counts.
const SIGHT: u32 = 0x20;
/// Column of an item with what is seen when it is used.
const EFFECT: usize = 26;
/// Others see how far it is.
const SHOWN: u32 = 0x2000;

impl Field {
    /// Uses a skill, now or as soon as it can be.
    pub(super) fn use_skill(&mut self, id: u16, level: u8) -> Vec<Vec<u8>> {
        let busy = self.busy();
        let own = &mut self.own.fight;
        let hunt = &mut self.hunt;
        if own.state == Doing::Uses
            || hunt.waiting
            || own.swing != Swing::None
            || matches!(hunt.aim, Aim::Asked(_))
        {
            hunt.next = Some((id, level));
        }
        hunt.order = Order::None;
        hunt.told = false;
        // Three skills are for whoever carries too much (`0x915090`).
        if !fight::may_use(own, hunt, busy)
            || self.waits()
            || !matches!(id, 0x95B | 0xD20 | 0xD21) && self.overloaded()
        {
            return Vec::new();
        }
        let flags = self.skills.get(&(id, level.max(1))).map_or(0, |s| s.flags);
        if let Some(key) = self.not_as_guest(flags) {
            self.notice(self.texts.get(key).to_owned());
            return Vec::new();
        }
        let (Some(skill), Some(place)) = (self.skills.get(&(id, level.max(1))), &mut self.place)
        else {
            return Vec::new();
        };
        let target = match skill.target {
            ssp::EITHER if self.hunt.choosy => ssp::ACTOR,
            ssp::EITHER => ssp::SELF,
            target => target,
        };
        let mut packets = Vec::from_iter(place.player.stop(&place.land.map));
        let wish = Wish::Skill(id, level);
        match target {
            ssp::SELF => {
                let random = self.hunt.random();
                packets.push(wire::cast(id, level, self.id, NOWHERE, random));
                self.own.fight.state = Doing::Casts;
                self.hunt.choosing = None;
            }
            ssp::ACTOR | ssp::GROUND => {
                self.hunt.choosing = Some((wish, target == ssp::GROUND));
                self.own.fight.state = Doing::Chooses;
            }
            _ => {}
        }
        packets
    }

    /// Lets the player choose for an item.
    pub(super) fn choose_for(&mut self, item: u32, ground: bool) -> Option<Vec<u8>> {
        let busy = self.busy();
        if !fight::may_use(&self.own.fight, &self.hunt, busy) {
            return None;
        }
        self.hunt.choosing = Some((Wish::Item(item), ground));
        self.hunt.order = Order::None;
        self.own.fight.state = Doing::Chooses;
        let place = self.place.as_mut()?;
        place.player.stop(&place.land.map)
    }

    /// The player does not want to choose any more. Gives whether there was something to choose.
    pub(super) fn unchoose(&mut self) -> bool {
        let chose = self.hunt.choosing.take().is_some();
        if chose && self.own.fight.state == Doing::Chooses {
            self.own.fight.state = Doing::Free;
        }
        chose
    }

    /// How far a wish reaches, and whether something in between is in the way. None if it cannot be fulfilled any more.
    fn reach(&self, wish: Wish, ground: bool, tables: &Tables) -> Option<(i32, bool)> {
        match wish {
            Wish::Skill(id, level) => {
                let skill = self.skills.get(&(id, level.max(1)))?;
                let range = fight::reach(skill, self.bag.range as u8, ground);
                Some((range, skill.flags & SIGHT != 0))
            }
            Wish::Item(id) => {
                let row = tables.items.get(&self.bag.get(id)?.kind)?;
                // TODO: scrolls reach as far as their row says, not their skill; add its column when one is off.
                Some((row.range, false))
            }
        }
    }

    /// What it does on the chosen one, or the way there.
    pub(super) fn on_actor(&mut self, wish: Wish, target: u32, tables: &Tables) -> Vec<Vec<u8>> {
        self.hunt.order = Order::None;
        let Some(place) = &self.place else {
            return Vec::new();
        };
        let own = place.player.walker.cell();
        let goal = match self.others.get(&target) {
            _ if target == self.id => own,
            Some((walker, _)) => walker.goal(&place.land.map),
            None => return Vec::new(),
        };
        if target != self.id {
            self.hunt.target = Some(target);
        }
        let order = Order::OnActor(wish, target);
        self.fulfil(wish, goal, (target, NOWHERE), order, tables)
    }

    pub(super) fn on_cell(
        &mut self,
        wish: Wish,
        cell: (i32, i32),
        tables: &Tables,
    ) -> Vec<Vec<u8>> {
        self.hunt.order = Order::None;
        let (Ok(x), Ok(y)) = (u8::try_from(cell.0), u8::try_from(cell.1)) else {
            return Vec::new();
        };
        let order = Order::OnCell(wish, cell);
        self.fulfil(wish, cell, (NOBODY, (x, y)), order, tables)
    }

    fn fulfil(
        &mut self,
        wish: Wish,
        goal: (i32, i32),
        (target, cell): (u32, (u8, u8)),
        order: Order,
        tables: &Tables,
    ) -> Vec<Vec<u8>> {
        let reach = self.reach(wish, target == NOBODY, tables);
        let (Some((range, sight)), Some(place)) = (reach, &mut self.place) else {
            self.unchoose();
            return Vec::new();
        };
        let map = &place.land.map;
        let own = place.player.walker.cell();
        if sight && !fight::sees(map, own, goal, false) {
            return Vec::new();
        }
        if !fight::within(own, goal, range) {
            if self.own.seat.is_none()
                && let Some(cell) = fight::approach(map, own, goal, range)
            {
                self.hunt.order = order;
                (self.hunt.choosing, self.own.fight.state) = (None, Doing::Free);
                place.player.go(map.centre(cell).into());
            }
            return Vec::new();
        }
        let packet = match wish {
            Wish::Skill(id, level) => wire::cast(id, level, target, cell, self.hunt.random()),
            Wish::Item(id) => item::use_on(id, target, cell),
        };
        if goal != own {
            let (x, z) = map.centre(goal);
            let here = place.player.walker.position(map);
            let degrees = crate::select::facing(here, Vec3::new(x, here.y, z));
            place.player.walker.face(degrees);
        }
        self.hunt.choosing = None;
        // An item has a state of its own in the client. Nothing is known of an answer to it that would end it here.
        self.own.fight.state = match wish {
            Wish::Skill(..) => Doing::Asks,
            Wish::Item(_) => Doing::Free,
        };
        vec![packet]
    }

    pub(super) fn skill(&mut self, news: Skill, tables: &Tables) -> Vec<Action> {
        let mut actions = Vec::new();
        match news {
            Skill::Casts {
                skill,
                level,
                result,
                actor,
                time,
                target,
                cell,
            } => {
                let known = self.skills.get(&(skill, level.max(1))).cloned();
                if result == 0
                    && let Some(known) = known
                {
                    self.cast(&known, actor, time, target, cell, tables);
                } else {
                    // `0x868600`
                    if actor == self.id && self.own.fight.state != Doing::Uses {
                        self.own.fight.state = Doing::Free;
                    }
                    let name = format!("GAME_SMSG_SKILL_USEERR{}", -i32::from(result));
                    let line = self.texts.get(&name).to_owned();
                    if result < 0 && result != -22 && !line.is_empty() && line != name {
                        self.notice(line);
                    }
                    if matches!(result, -2 | -38..=-34 | -65) {
                        self.start((On::User, 4000), GENERAL, actor, None, None);
                    }
                }
            }
            Skill::Stops(id) => {
                // This also stops what its skills did (`0x8f9a20`).
                self.shows.effects.stop_of(id, CASTING | SKILL);
                if id == self.id {
                    self.unchoose();
                }
                if let Some((_, actor)) = someone!(self, id) {
                    actor.fight.casting = None;
                    if actor.fight.state != Doing::Uses {
                        actor.fight.state = Doing::Free;
                        if !actor.fight.dead() {
                            actor.stand();
                        }
                    }
                }
            }
            Skill::Works {
                skill,
                level,
                caster,
                target,
                cell,
                hits,
            } => {
                let work = Work {
                    skill: (skill, level.max(1)),
                    target,
                    cell,
                    hits,
                };
                // The server only knows the pose from who takes it (`0x81ab30`).
                if caster == self.id && fight::goes_on(skill) == Some(look::STAND) {
                    let motion = self.skills.get(&work.skill).map_or(0, |s| s.motions[2]);
                    let motion = u16::try_from(motion).ok().filter(|&m| m > 0);
                    actions.extend(motion.map(|m| Action::Send(map::act(m, true))));
                }
                self.show_use(caster, work, tables);
            }
            Skill::UnitHits { unit, hits } => {
                let unit = self.shows.unit(unit);
                let skill =
                    unit.and_then(|(skill, at)| Some((self.skills.get(&skill)?.clone(), at)));
                if let Some((skill, at)) = &skill
                    && let Some(place) = &self.place
                    && skill.kind == 2
                    && skill.effects[8] > 0
                {
                    let cell = place.land.map.cell_at(at.x, at.z);
                    let start = Start::on_cell(skill.effects[8], cell, GENERAL);
                    self.shows.effects.start(start);
                }
                let number = skill.map_or(0, |(skill, _)| match skill.kind {
                    9 => skill.effects[2],
                    2 => skill.effects[4],
                    _ => 0,
                });
                for hit in hits {
                    if hit.target == self.id && hit.flags & fight::HARMLESS == 0 {
                        actions.push(Action::Send(blows::ready(true)));
                    }
                    self.land(None, &hit, tables);
                    if number > 0 && self.stands_at(hit.target).is_some() {
                        let start = Start::on(number, hit.target, GENERAL);
                        self.shows.effects.start(start);
                    }
                }
            }
            Skill::List { .. } | Skill::Learnt { .. } => {
                let levels = &mut self.me.levels;
                match self.learnt.hear(news, levels, &self.skills, &self.texts) {
                    Some(skills::Deed::Line(line)) => self.notice(line),
                    Some(skills::Deed::Send(packet)) => actions.push(Action::Send(packet)),
                    None => {}
                }
            }
        }
        actions
    }

    fn cast(
        &mut self,
        skill: &ssp::Skill,
        id: u32,
        time: u32,
        target: u32,
        cell: (u8, u8),
        tables: &Tables,
    ) {
        if !self.flush(id, true, tables) {
            return;
        }
        let [start, goes_on, _] = skill.motions;
        let place = self.place.as_ref();
        let there = match skill.target {
            ssp::ACTOR | ssp::EITHER if target != id => self.stands_at(target),
            ssp::GROUND => place.map(|p| {
                let (x, z) = p.land.map.centre((cell.0.into(), cell.1.into()));
                Vec3::new(x, 0.0, z)
            }),
            _ => None,
        };
        if let Some((there, here)) = there.zip(self.stands_at(id))
            && let Some((walker, actor)) = someone!(self, id)
            && !actor.fight.stiff
        {
            walker.face(crate::select::facing(here, there));
        }
        let Some((_, actor)) = someone!(self, id) else {
            return;
        };
        // -1 has no clip, with which the client lets the one before go on.
        let own = |number: i16| (number > 0).then(|| look::motion(number as u16));
        actor.fight.casting = Some(Casting {
            skill: (skill.id, skill.level),
            elapsed: 0.0,
            total: time as f32,
            shown: skill.flags & SHOWN != 0,
            motion: own(goes_on),
        });
        actor.fight.state = Doing::Casts;
        if skill.starts() && start != -1 {
            let motion = own(start).unwrap_or(tables.act(actor.set, fight::CAST));
            let loader = &mut self.loader;
            actor.start(fight::CAST, motion, false, true, tables, loader);
        }
        let at = Some((cell.0.into(), cell.1.into()));
        for effect in skill.casting() {
            self.start(effect, CASTING | SKILL, id, Some(target), at);
        }
    }

    /// An effect of a skill, if those that it is on are there. Cells are only for skills that have one.
    fn start(
        &mut self,
        (on, number): (On, u32),
        flags: u32,
        user: u32,
        target: Option<u32>,
        cell: Option<(i32, i32)>,
    ) {
        let there = |id: &u32| self.stands_at(*id).is_some();
        let start = match on {
            On::User => Some(user)
                .filter(there)
                .map(|id| Start::on(number, id, flags)),
            On::Target | On::Each => target.filter(there).map(|id| Start::on(number, id, flags)),
            On::Flight | On::FlightEach => target
                .filter(there)
                .map(|id| Start::between(number, user, id, flags)),
            On::Cell => cell.map(|cell| Start {
                user: Some(user),
                ..Start::on_cell(number, cell, flags)
            }),
            // Only [`Self::work`] has these.
            On::Place => None,
        };
        if let Some(start) = start {
            self.shows.effects.start(start);
        }
    }

    /// The caster does what it has cast.
    fn show_use(&mut self, id: u32, work: Work, tables: &Tables) {
        self.shows.effects.stop_of(id, CASTING);
        // Only monsters, pets and partners shout what they do.
        if let Some(skill) = self.skills.get(&work.skill)
            && matches!(id, 10_000..30_000 | 110_000..120_000)
            && !matches!(&*skill.name, "" | " ")
            && self.pets.heard(id, self.id)[0]
        {
            self.company.say(id, &skill.name, false);
        }
        for hit in &work.hits {
            if let Some((_, actor)) = someone!(self, hit.target) {
                actor.engage(tables, &mut self.loader);
            }
        }
        if !self.flush(id, true, tables) {
            return self.work(id, work, tables);
        }
        let skill = self.skills.get(&work.skill);
        let motion = skill.map_or(0, |s| s.motions[2]);
        let Some((walker, actor)) = someone!(self, id) else {
            return;
        };
        let walks = walker.gait.is_some();
        actor.fight.casting = None;
        // Different here: the original is busy until the next motion starts, though nothing shows. What was done
        // counts at once there too, as no clip says when (`0x8be930`).
        if motion == -1 {
            return self.work(id, work, tables);
        }
        let own = (motion > 0).then(|| look::motion(motion as u16));
        let clip = own.unwrap_or(tables.act(actor.set, fight::USE));
        let loader = &mut self.loader;
        // It is not busy with these, and what they did counts at once: none of their clips hits.
        if let Some(code) = own.and_then(|_| fight::goes_on(work.skill.0)) {
            actor.fight.state = Doing::Free;
            actor.start(code, clip, true, true, tables, loader);
            actor.fight.slides = work.skill.0 == fight::DECEPTION && walks;
            return self.work(id, work, tables);
        }
        // A use motion runs one and a half times as fast, which depends on the state.
        actor.fight.state = Doing::Asks;
        actor.start(fight::USE, clip, false, true, tables, loader);
        actor.fight.state = Doing::Uses;
        actor.fight.struck = false;
        actor.fight.works.push_back(work);
    }

    /// What a skill did comes to be seen (`0x8bec20`).
    pub(super) fn work(&mut self, caster: u32, work: Work, tables: &Tables) {
        let skill = self.skills.get(&work.skill);
        let effects = skill.map_or_else(Vec::new, ssp::Skill::results);
        let shifted = skill.is_some_and(ssp::Skill::shifted);
        let (each, once): (Vec<_>, Vec<_>) = effects
            .into_iter()
            .partition(|(on, _)| matches!(on, On::Each | On::FlightEach));
        let (x, y) = work.cell;
        let cell = (x != 0xFF && y != 0xFF).then_some((x.into(), y.into()));
        let place = self.place.as_ref().zip(cell).map(|(place, cell)| {
            let map = &place.land.map;
            let (x, z) = map.centre(cell);
            let aside = if shifted { 50.0 } else { 0.0 };
            Vec3::new(x + aside, map.ground(x, z), z - aside)
        });
        for (on, number) in once {
            match place {
                Some(at) if on == On::Place => {
                    self.shows.effects.start(Start {
                        user: Some(caster),
                        ..Start::at(number, at, SKILL)
                    });
                }
                _ => self.start((on, number), SKILL, caster, work.target, cell),
            }
        }
        for hit in &work.hits {
            self.land(Some(caster), hit, tables);
            // This one shows nothing on the caster itself.
            if work.skill.0 == 2230 && hit.target == caster {
                continue;
            }
            for &effect in &each {
                self.start(effect, SKILL, caster, Some(hit.target), None);
            }
        }
    }

    /// Something on the ground, or an item that somebody has used (`0x8be210`).
    pub(super) fn world(&mut self, news: World, tables: &Tables) {
        let Some(place) = &self.place else { return };
        let map = &place.land.map;
        let on_ground = |x: f32, z: f32| Vec3::new(x, map.ground(x, z), z);
        match news {
            World::Unit {
                id,
                skill,
                cell: (x, y),
                speed,
                direction,
            } => {
                if let Some(skill) = self.skills.get(&skill) {
                    let (x, z) = map.centre((x.into(), y.into()));
                    let at = on_ground(x, z);
                    self.shows.appear(id, skill, at, speed, direction);
                }
            }
            World::UnitMoves { id, to: (x, z) } => {
                let goal = on_ground(x.into(), z.into());
                // `0x8c3870` looks for the first level, whatever level it has.
                let skill = self.shows.unit(id).map(|((skill, _), _)| skill);
                if skill.is_some_and(|skill| self.skills.contains_key(&(skill, 1))) {
                    self.shows.send(id, goal);
                }
            }
            World::UnitGone(id) => self.shows.fetch(id),
            World::Used {
                item,
                user,
                hits,
                own,
                cell,
            } => {
                let Some(item) = tables.items.get(&item) else {
                    return;
                };
                let number = item.column(EFFECT) as u32;
                let seen = number > 0;
                if own && seen && self.stands_at(user).is_some() {
                    let start = Start::on(number, user, GENERAL);
                    self.shows.effects.start(start);
                }
                for hit in &hits {
                    let Some(at) = self.stands_at(hit.target) else {
                        continue;
                    };
                    if seen {
                        let start = Start::between(number, user, hit.target, GENERAL);
                        self.shows.effects.start(start);
                    }
                    self.numbers.hit(hit, hit.target == self.id, at.y);
                }
                if let Some((x, y)) = cell.filter(|_| seen) {
                    self.shows.effects.start(Start {
                        user: Some(user),
                        ..Start::on_cell(number, (x.into(), y.into()), GENERAL)
                    });
                }
            }
            // `Field::hear_world` has all others.
            _ => {}
        }
    }

    /// The cells to mark on the ground while the player chooses (`0x9188e0`, `0x918b10`). Empty if it is too far.
    pub(super) fn aimed(&self, under: Option<u32>, tables: &Tables) -> Vec<(i32, i32)> {
        let Some((wish, ground)) = self.hunt.choosing else {
            return Vec::new();
        };
        let Some(place) = &self.place else {
            return Vec::new();
        };
        let own = place.player.walker.cell();
        let goal = match ground {
            true => self.pick(),
            false => under.and_then(|id| match self.others.get(&id) {
                _ if id == self.id => Some(own),
                Some((walker, _)) => Some(walker.goal(&place.land.map)),
                None => None,
            }),
        };
        let reach = self.reach(wish, ground, tables);
        let Some((goal, (range, _))) = goal.zip(reach) else {
            return Vec::new();
        };
        if !fight::within(own, goal, range) {
            return Vec::new();
        }
        let shape = match wish {
            Wish::Skill(id, level) => self.skills.get(&(id, level.max(1))),
            Wish::Item(_) => None,
        };
        let from = match shape {
            Some(s) if matches!(s.area.0, 3 | 11) => fight::origin(s.flags, own, goal),
            _ => own,
        };
        fight::area(shape.map_or((1, 0), |s| s.area), from, goal)
    }

    /// Stops a fight on another map (`0x915370`). In the middle of a blow the client says nothing.
    /// Different here: nothing that waits for the server stays, as no answer of the old map can come any more.
    pub(super) fn lay_down(&mut self) -> Option<Vec<u8>> {
        let own = &mut self.own.fight;
        let packet = (own.swing == Swing::None).then(|| blows::ready(false));
        (own.swing, own.state, own.casting) = (Swing::None, Doing::Free, None);
        own.blows.clear();
        own.works.clear();
        let hunt = &mut self.hunt;
        (hunt.lock, hunt.target, hunt.order) = (false, None, Order::None);
        (hunt.waiting, hunt.aim, hunt.next) = (false, Aim::None, None);
        hunt.choosing = None;
        // Nor does it go on casting or aiming there.
        if !self.own.fight.dead() {
            self.own.stand();
        }
        packet
    }
}
