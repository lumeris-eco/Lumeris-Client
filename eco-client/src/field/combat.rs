//! Fights in a map: whom the player attacks, what the server says of blows, and what is seen of them.
//!
//! From eco.exe: a click on somebody `0x91c5f0`, orders `0x912eb0`, `0x9132a0` and `0x912f20`, again after a walk `0x53a3f0`
//! and `0x8d1da0`, every frame `0x53bcb0`, `0x8f36c0` and `0x915840`, blows `0x8be500`, `0x8bd130`, `0x9004f0`, `0x8f8640` and
//! `0x8c0a50`, own death `0x53c620` and `0x88f1e0`, giving up `0x915520`.

use super::*;
use crate::actor;
use crate::arena::Stands;
use crate::effect::{CASTING, GENERAL, MOTION};
use crate::fight::{self, Aim, Blow, Fighter, State as Doing, Swing};
use crate::look;
use crate::numbers;
use eco_protocol::fight::{self as wire, Fight, Hit};

/// Asks whether to go to the save point. The number is not the client's, which has none for it.
pub(super) const RETURN: u16 = 0x2F0A;
/// From death until that is asked.
const DEATH_SECONDS: f32 = 2.5;

/// The walker and the figure of somebody, the player included.
macro_rules! someone {
    ($field:expr, $id:expr) => {
        find(
            $id,
            $field.id,
            &mut $field.own,
            $field.place.as_mut(),
            &mut $field.others,
        )
    };
}
pub(super) use someone;

pub(super) fn find<'a>(
    id: u32,
    own_id: u32,
    own: &'a mut Actor,
    place: Option<&'a mut Place>,
    others: &'a mut BTreeMap<u32, (Walker, Actor)>,
) -> Option<(&'a mut Walker, &'a mut Actor)> {
    if id == own_id {
        return Some((&mut place?.player.walker, own));
    }
    others.get_mut(&id).map(|(walker, actor)| (walker, actor))
}

/// Kind of the weapon in the hand that counts.
fn weapon(actor: &Actor) -> u32 {
    match &actor.body {
        Some(Body::Person(_, outfit)) => look::weapon_kind(outfit),
        _ => 0,
    }
}

/// What the type of a monster says about it.
pub(super) fn mark(kind: &str, fight: &mut Fighter) {
    fight.stiff = kind.contains("_NODIR");
    fight.aloof = kind.contains("_NOTOUCH");
    fight.barless = fight.aloof || kind.contains("_NOHPVIEW");
}

impl Field {
    /// Kind of the own weapon.
    pub(super) fn weapon(&self) -> u32 {
        weapon(&self.own)
    }

    /// News that also tell something for a fight.
    pub(super) fn note(&mut self, news: &News) {
        match *news {
            News::Points {
                actor,
                most,
                points,
            } => {
                if let Some((_, actor)) = someone!(self, actor) {
                    match most {
                        true => actor.fight.most = points,
                        false => actor.fight.points = points,
                    }
                }
            }
            News::Move { actor, .. } if self.hunt.target == Some(actor) => self.hunt.moved = true,
            _ => {}
        }
    }

    pub(super) fn fight(&mut self, news: Fight, tables: &Tables) -> Vec<Action> {
        let mut actions = Vec::new();
        match news {
            Fight::Blows {
                attacker,
                kind,
                hits,
                delay,
            } => self.blows(attacker, kind, &hits, delay, tables, &mut actions),
            Fight::Ready { actor, on } => {
                if let Some((_, actor)) = someone!(self, actor) {
                    actor.fight.ready = on;
                    match on {
                        true => actor.engage(tables, &mut self.loader),
                        // A guess: whoever stands ready after a blow puts the weapon away.
                        false if !actor.holds() && !actor.fight.dead() => actor.stand(),
                        false => {}
                    }
                }
            }
            Fight::Aims => {
                let Aim::Asked(target) = self.hunt.aim else {
                    return actions;
                };
                self.hunt.aim = Aim::Ready(target);
                let draw = match weapon(&self.own) {
                    10 => fight::DRAW_BOW,
                    11..=13 => fight::DRAW_GUN,
                    _ => fight::READY,
                };
                self.own.act(draw, 0, false, true, tables, &mut self.loader);
            }
            Fight::Lowers => {
                (self.hunt.aim, self.hunt.lock) = (Aim::None, false);
                self.own.stand();
            }
            Fight::States { actor, words } => {
                let me = actor == self.id;
                let was = self.own.fight.dead();
                let works = self.flush(actor, words[0] & 0x200 != 0, tables);
                if let Some((_, someone)) = someone!(self, actor) {
                    let person = someone.personal();
                    let before = someone.fight.words;
                    self.shows.become_so(actor, person, &before, &words);
                    someone.fight.tints.become_so(&before, &words);
                    someone.become_so(words, tables, &mut self.loader);
                }
                if works {
                    self.shows.effects.stop_of(actor, CASTING);
                }
                if me && was != self.own.fight.dead() {
                    match was {
                        false => actions.extend(self.die(tables)),
                        true => self.desktop.close(RETURN),
                    }
                }
            }
        }
        actions
    }

    /// Everything that still waits for somebody to strike counts at once, if `now`. Gives `now`.
    pub(super) fn flush(&mut self, id: u32, now: bool, tables: &Tables) -> bool {
        let Some((_, actor)) = someone!(self, id).filter(|_| now) else {
            return false;
        };
        let (blows, works) = (
            std::mem::take(&mut actor.fight.blows),
            std::mem::take(&mut actor.fight.works),
        );
        (actor.fight.swing, actor.fight.state) = (Swing::None, Doing::Free);
        for blow in blows.into_iter().filter(|blow| blow.kind != -1) {
            self.land(Some(id), &blow.hit, tables);
        }
        for work in works {
            self.work(id, work, tables);
        }
        true
    }

    fn blows(
        &mut self,
        attacker: u32,
        kind: i8,
        hits: &[Hit],
        delay: i32,
        tables: &Tables,
        actions: &mut Vec<Action>,
    ) {
        if attacker == self.id {
            self.hunt.waiting = false;
            if let Some(place) = &mut self.place {
                place.player.walker.stop();
            }
        }
        for hit in hits {
            if let Some((_, actor)) = someone!(self, hit.target) {
                actor.engage(tables, &mut self.loader);
            }
        }
        if !self.flush(attacker, true, tables) {
            // Nobody is seen to strike.
            for hit in hits {
                self.react(hit, tables);
            }
            return;
        }
        let part = delay / (hits.len().max(1) as i32);
        if let Some((_, actor)) = someone!(self, attacker) {
            let blow = |(nth, &hit)| Blow {
                kind,
                hit,
                delay: part,
                nth,
            };
            actor.fight.blows = hits.iter().enumerate().map(blow).collect();
        }
        for _ in hits.iter().filter(|hit| hit.target == self.id) {
            actions.push(Action::Send(wire::ready(true)));
        }
        self.strike(attacker, tables);
    }

    /// Starts the first blow that waits.
    fn strike(&mut self, id: u32, tables: &Tables) {
        let Some((_, actor)) = someone!(self, id) else {
            return;
        };
        while actor.fight.blows.front().is_some_and(|b| b.kind == -1) {
            actor.fight.blows.pop_front();
        }
        let Some(&blow) = actor.fight.blows.front() else {
            return;
        };
        let critical = blow.hit.flags & fight::CRITICAL != 0;
        let what = usize::from(blow.kind.rem_euclid(3) as u8) + if critical { 3 } else { 0 };
        if !actor.fight.stiff && blow.hit.target != id {
            self.look_at(id, blow.hit.target);
        }
        if let Some((_, actor)) = someone!(self, id) {
            let what = fight::SWINGS[what];
            actor.act(what, blow.nth, false, false, tables, &mut self.loader);
            (actor.fight.swing, actor.fight.struck) = (Swing::Raised, false);
            actor.fight.victim = Some(blow.hit.target);
        }
    }

    /// Turns somebody to somebody else at once.
    pub(super) fn look_at(&mut self, id: u32, target: u32) {
        let (here, there) = (self.stands_at(id), self.stands_at(target));
        if let Some((here, there)) = here.zip(there)
            && let Some((walker, _)) = someone!(self, id)
        {
            walker.face(crate::select::facing(here, there));
        }
    }

    /// Where somebody is.
    pub(super) fn stands_at(&self, id: u32) -> Option<Vec3> {
        let place = self.place.as_ref()?;
        let walker = match self.others.get(&id) {
            _ if id == self.id => &place.player.walker,
            Some((walker, _)) => walker,
            None => return None,
        };
        Some(walker.position(&place.land.map))
    }

    /// What is seen of somebody who is hit.
    fn react(&mut self, hit: &Hit, tables: &Tables) {
        let Some((_, actor)) = someone!(self, hit.target) else {
            return;
        };
        let loader = &mut self.loader;
        let evades = fight::MISS | fight::AVOID | fight::GUARD;
        // TODO: without the motions of flags 0x10000 and 0x20000, add them once a server sends those.
        match hit.flags {
            f if f & fight::HARMLESS != 0 => {}
            f if f & evades != 0 => {
                actor.act(fight::READY, 0, false, false, tables, loader);
            }
            f if f & fight::HP != 0 => {
                actor.act(fight::HURT, 0, false, false, tables, loader);
            }
            _ => {}
        }
        if hit.flags & fight::DIES != 0 {
            // For that it counts as dead already, so that nothing it does keeps it up.
            let words = actor.fight.words;
            actor.fight.words[0] |= fight::IS_DEAD;
            actor.act(fight::FALL, 0, false, true, tables, loader);
            actor.fight.words = words;
        }
    }

    /// One hit: the motion, the numbers and the sparks. No `from` if the clip did not say when it hits.
    pub(super) fn land(&mut self, from: Option<u32>, hit: &Hit, tables: &Tables) {
        self.react(hit, tables);
        let me = hit.target == self.id;
        let hand = from.and_then(|id| someone!(self, id).map(|(_, actor)| weapon(actor)));
        let Some(at) = self.stands_at(hit.target) else {
            return;
        };
        self.numbers.hit(hit, me, at.y);
        let flag = |bits: u32| hit.flags & bits != 0;
        let harmless = flag(fight::HARMLESS);
        // Of what the attacker wears only in the middle of a blow (`0x8fe380`).
        let own = from.and_then(|id| match someone!(self, id)?.1 {
            actor if actor.fight.swing == Swing::None => None,
            actor => match &actor.body {
                Some(Body::Person(_, outfit)) => Some(tables.sparks(outfit)),
                _ => None,
            },
        });
        // TODO: without the sparks of `+0x123a0`, add them once a server sends more than 0 there.
        let sparks = match own.filter(|own| !own.is_empty()) {
            Some(own) => own,
            None => fight::spark(hand.unwrap_or(0), me).into_iter().collect(),
        };
        for id in sparks.into_iter().filter(|_| flag(fight::SPARK)) {
            let start = Start::between(id, from.unwrap_or(hit.target), hit.target, MOTION);
            self.shows.effects.start(start);
        }
        let sparks = [
            (flag(fight::CRITICAL) && !harmless).then_some(if me { 8041 } else { 8006 }),
            flag(fight::AVOID).then_some(8037),
            flag(fight::GUARD).then_some(8042),
        ];
        for id in sparks.into_iter().flatten() {
            let start = Start::between(id, from.unwrap_or(hit.target), hit.target, 0);
            self.shows.effects.start(start);
        }
        let evaded = fight::HARMLESS | fight::MISS | fight::AVOID | fight::GUARD;
        let guarded = someone!(self, hit.target)
            .is_some_and(|(_, actor)| actor.fight.words[5] & fight::GUARDED != 0);
        if guarded && !flag(evaded) {
            let start = match from {
                Some(from) => Start::between(4221, from, hit.target, GENERAL),
                None => Start::on(4222, hit.target, GENERAL),
            };
            self.shows.effects.start(start);
        }
        if flag(fight::ENDS) && from == Some(self.id) && self.hunt.last == Some(hit.target) {
            self.hunt.lock = false;
        }
    }

    /// Every frame: whoever strikes hits, and goes on with the next blow.
    fn exchange(&mut self, tables: &Tables) {
        let ids: Vec<u32> = self.others.keys().copied().chain([self.id]).collect();
        for id in ids {
            let Some((_, actor)) = someone!(self, id) else {
                continue;
            };
            let waits = actor.fight.swing == Swing::Raised || !actor.fight.works.is_empty();
            let says = actor.strikes();
            if std::mem::take(&mut actor.fight.struck) || (waits && !says) {
                if let Some(work) = actor.fight.works.pop_front() {
                    if says && actor.fight.state == Doing::Uses {
                        actor.fight.state = Doing::Free;
                    }
                    self.work(id, work, tables);
                } else {
                    let hurries = says && actor.fight.hurries(weapon(actor));
                    let blow = actor.fight.blows.pop_front();
                    if actor.fight.swing == Swing::Raised {
                        actor.fight.swing = if hurries { Swing::None } else { Swing::Struck };
                    }
                    if let Some(blow) = blow {
                        self.land(says.then_some(id), &blow.hit, tables);
                    }
                }
            }
            let Some((_, actor)) = someone!(self, id) else {
                continue;
            };
            if !actor.fight.holds() && !actor.fight.dead() && !actor.fight.blows.is_empty() {
                self.strike(id, tables);
            }
        }
    }

    /// Whether somebody is still there to be attacked.
    fn alive(&self, id: u32) -> bool {
        let there = self.others.get(&id).map(|(_, actor)| actor);
        there.is_some_and(|actor| actor.visible() && !actor.fight.dead())
    }

    /// Whether the player carries too much to fight, which is said once (`0x8e7c00`).
    pub(super) fn overloaded(&mut self) -> bool {
        let over = |i: usize| self.bag.load[i] / 10 > self.bag.most[i] / 10;
        let line = match () {
            _ if over(0) => "GAME_CAPACITY_OVER",
            _ if over(1) => "GAME_PAYLOAD_OVER",
            _ => {
                self.hunt.told = false;
                return false;
            }
        };
        if !std::mem::replace(&mut self.hunt.told, true) {
            self.notice(self.texts.get(line).to_owned());
        }
        true
    }

    /// Attacks somebody, or goes there first. `twice`: with a second click; None if nobody clicked.
    pub(super) fn attack(
        &mut self,
        target: u32,
        twice: Option<bool>,
        tables: &Tables,
    ) -> Vec<Vec<u8>> {
        let kind = weapon(&self.own);
        let shoots = fight::ranged(kind);
        let before = std::mem::take(&mut self.hunt.order);
        let busy = self.busy();
        let foe = self.others.get(&target);
        let enemy = foe.is_some_and(|(_, foe)| self.stands(target, foe) == Stands::Enemy);
        let Some((_, foe)) = self.others.get_mut(&target) else {
            return Vec::new();
        };
        // `0x912eb0`
        if kind == 32 {
            return Vec::new();
        }
        let hunt = &mut self.hunt;
        hunt.target = Some(target);
        // Who fights in nothing leaves players alone, and so does everybody friends.
        let peace = !enemy || matches!(self.own.camp.modes[0], 0 | 2);
        if matches!(foe.kind, Kind::Player | Kind::Pet) && peace {
            return Vec::new();
        }
        foe.engage(tables, &mut self.loader);
        hunt.lock |= match hunt.lock_by {
            0 => true,
            1 => twice == Some(true),
            _ => false,
        };
        if twice.is_some() {
            hunt.told = false;
        }
        let may = fight::may_attack(&self.own.fight, hunt, busy)
            && self.own.seat.is_none()
            && !self.overloaded();
        let (Some(place), Some((walker, _))) = (&mut self.place, self.others.get(&target)) else {
            return Vec::new();
        };
        let hunt = &mut self.hunt;
        let map = &place.land.map;
        let (own, there) = (place.player.walker.cell(), walker.goal(map));
        let range = self.bag.range as i32;
        if !fight::within(own, there, range) {
            let cell = may.then(|| fight::approach(map, own, there, range));
            let Some(cell) = cell.flatten() else {
                return Vec::new();
            };
            hunt.order = Order::Attack(target);
            place.player.go(map.centre(cell).into());
            return match before {
                Order::Attack(_) => Vec::new(),
                _ => vec![wire::ready(true)],
            };
        }
        if !fight::sees(map, own, there, false) {
            hunt.lock = false;
            let line = self.texts.get("GAME_SMSG_PHISBATTLE_LOOK_ERR").to_owned();
            self.notice(line);
            return Vec::new();
        }
        if !may {
            return Vec::new();
        }
        let mut packets = Vec::from_iter(place.player.stop(map));
        if shoots {
            hunt.aim = Aim::Asked(target);
            packets.insert(0, wire::aim(target));
            let what = match kind {
                10 => Some(35),
                11..=13 => Some(39),
                20 | 21 => Some(fight::READY),
                _ => None,
            };
            if let Some(what) = what {
                self.own.act(what, 0, true, false, tables, &mut self.loader);
            }
            self.look_at(self.id, target);
        } else {
            packets.push(self.shoot(target));
        }
        packets.push(wire::ready(true));
        packets
    }

    /// `0x816e70`
    fn shoot(&mut self, target: u32) -> Vec<u8> {
        self.hunt.waiting = true;
        self.hunt.last = Some(target);
        wire::attack(target, self.hunt.random())
    }

    /// Gives the fight up. `whole`: not only what comes next (`0x915520`).
    pub(super) fn give_up(&mut self, whole: bool) -> Vec<Vec<u8>> {
        let mut packets = vec![wire::ready(false)];
        let hunt = &mut self.hunt;
        (hunt.order, hunt.lock, hunt.target) = (Order::None, false, None);
        if whole {
            if std::mem::take(&mut hunt.waiting) {
                packets.push(wire::STOP.to_vec());
            }
            // Different here: without waiting for the answer, as Lumeris gives none and nobody could walk again.
            if std::mem::take(&mut hunt.aim) != Aim::None {
                packets.push(wire::LOWER.to_vec());
                self.own.stand();
            }
        }
        packets
    }

    /// The same for the arrow keys, which the client does in every frame that one is down.
    /// Different here: only if there is something to give up, which spares the server the rest.
    pub(super) fn walk_off(&mut self) -> Vec<Vec<u8>> {
        self.shows.mark(None);
        let hunt = &self.hunt;
        let fights = hunt.lock || hunt.target.is_some() || hunt.order != Order::None;
        match fights {
            true => self.give_up(false),
            false => Vec::new(),
        }
    }

    /// The own character has died (`0x53c620`).
    fn die(&mut self, tables: &Tables) -> Vec<Action> {
        let hunt = &mut self.hunt;
        (hunt.target, hunt.order, hunt.lock) = (None, Order::None, false);
        (hunt.waiting, hunt.aim, hunt.next) = (false, Aim::None, None);
        hunt.choosing = None;
        hunt.died = Some(DEATH_SECONDS);
        self.mouse = Mouse::default();
        if let Some(place) = &mut self.place {
            place.player.walker.stop();
        }
        self.event.end(&mut self.desktop);
        let mut actions = self.close_deals(tables);
        // The script may have covered the screen, or hidden the player and the pet. Different here: also when it has only begun
        // to, as what would undo that is gone.
        self.hidden = false;
        self.hide_pet(false);
        if self.state == State::Playing && self.fade.hides() {
            self.fade.show_in(0.3);
        }
        actions.push(Action::Send(wire::DIED.to_vec()));
        actions
    }

    /// `0x88f1e0`
    fn ask_to_return(&mut self, tables: &Tables, text: &Text) {
        let question = self.texts.get("GAME_RETURN_SAVE_POINT");
        let mut window = message_box(question, text, self.desktop.size);
        (window.id, window.modal) = (RETURN, false);
        let active = self.desktop.active();
        self.desktop.open(window);
        match active {
            Some(id) => self.desktop.show(id),
            None => self.desktop.leave(),
        }
        if !self.own.lies() {
            let loader = &mut self.loader;
            self.own.act(fight::FALL, 0, false, true, tables, loader);
        }
    }

    /// The answer. The window goes away by itself with the next life.
    pub(super) fn go_back(&mut self) -> Vec<Action> {
        self.desktop.close(RETURN);
        match self.own.fight.dead() {
            true => vec![Action::Send(wire::RETURN.to_vec())],
            false => Vec::new(),
        }
    }

    /// The next frame of a fight. `arrived`: the character has just stopped walking.
    pub(super) fn fight_on(
        &mut self,
        dt: f32,
        arrived: bool,
        tables: &Tables,
        text: &Text,
        actions: &mut Vec<Action>,
    ) {
        self.numbers.update(dt);
        if let Some(line) = self.learnt.said.take() {
            self.desktop
                .open(message_box(&line, text, self.desktop.size));
        }
        let clicked = self.hunt.clicked.map(|(id, left)| (id, left - dt));
        self.hunt.clicked = clicked.filter(|(_, left)| *left > 0.0);
        self.exchange(tables);
        for actor in self
            .others
            .values_mut()
            .map(|(_, actor)| actor)
            .chain([&mut self.own])
        {
            if let Some(casting) = &mut actor.fight.casting {
                casting.elapsed = (casting.elapsed + dt * 1000.0).min(casting.total);
            }
        }
        if self.hunt.target.is_some_and(|id| !self.alive(id)) {
            let hunt = &mut self.hunt;
            (hunt.waiting, hunt.lock, hunt.target) = (false, false, None);
        }
        if self.hunt.waiting && self.hunt.last.is_none_or(|id| !self.alive(id)) {
            let hunt = &mut self.hunt;
            (hunt.last, hunt.waiting, hunt.lock) = (None, false, false);
        }
        let mut packets = Vec::new();
        let moved = std::mem::take(&mut self.hunt.moved);
        if arrived || moved {
            packets.extend(match self.hunt.order {
                Order::None => Vec::new(),
                Order::Attack(target) => self.attack(target, None, tables),
                Order::OnActor(wish, target) => self.on_actor(wish, target, tables),
                Order::OnCell(wish, cell) if arrived => self.on_cell(wish, cell, tables),
                Order::Talk(npc) if arrived => self.talk(npc),
                Order::Take(id) if arrived => self.take(id, tables),
                Order::Golem(id) if arrived => self.visit_golem(id),
                Order::OnCell(..) | Order::Talk(_) | Order::Take(_) | Order::Golem(_) => Vec::new(),
            });
        }
        if let Some((id, level)) = self.hunt.next.take() {
            self.hunt.lock = false;
            packets.extend(self.use_skill(id, level));
        } else if let Some(target) = self.hunt.target
            && self.hunt.lock
            && self.hunt.order == Order::None
        {
            packets.extend(self.attack(target, None, tables));
        }
        // `0x91b8a0`
        let lowers = std::mem::take(&mut self.hunt.lowers);
        if let Aim::Ready(target) = self.hunt.aim {
            if !self.hunt.held {
                self.hunt.aim = Aim::None;
                packets.push(self.shoot(target));
            } else if lowers {
                packets.push(wire::LOWER.to_vec());
            }
        }
        actions.extend(packets.into_iter().map(Action::Send));
        self.shows.select(self.hunt.target);
        if let Some(left) = &mut self.hunt.died {
            *left -= dt;
            if *left <= 0.0 {
                self.hunt.died = None;
                if self.own.fight.dead() {
                    self.ask_to_return(tables, text);
                }
            }
        }
    }

    /// Bars and numbers over the heads (`0x8dec20`).
    pub(super) fn draw_fight(&mut self, painter: &mut Painter, options: &Options, tables: &Tables) {
        self.hunt.lock_by = options.named("TargetLock");
        self.hunt.choosy = options.named("HybridType") == 1;
        let Some(place) = &self.place else { return };
        let map = &place.land.map;
        let shows = |name: &str, chosen: bool| match options.named(name) {
            0 => true,
            2 => chosen,
            _ => false,
        };
        let at_feet = options.named("BarPos") == 1;
        let others = self.others.iter().map(|(id, (w, a))| (*id, w, a));
        let own = (self.state != State::Appearing && !self.hidden).then_some((
            self.id,
            &place.player.walker,
            &self.own,
        ));
        for (id, walker, actor) in others.chain(own) {
            let me = id == self.id;
            let kinds: Vec<usize> = match actor.kind {
                _ if me => {
                    let names = ["MyHPBar", "MyMPBar", "MySpBar", "MyEpBar"];
                    let shown = (0..4).filter(|&i| options.named(names[i]) == 0);
                    shown.collect()
                }
                actor::Kind::Monster { .. } if !actor.fight.barless => {
                    let chosen = self.hunt.target == Some(id);
                    let shown = shows("MobHPBarType", chosen) && actor.visible();
                    shown.then_some(0).into_iter().collect()
                }
                actor::Kind::Player | actor::Kind::Pet => {
                    let mut party = self.company.circle.members.iter();
                    let mine = actor.person > 0 && party.any(|p| p.id == actor.person);
                    shows("HPBarType", mine).then_some(0).into_iter().collect()
                }
                _ => Vec::new(),
            };
            let feet = actor.feet(walker.position(map));
            // The own ones stay for whoever possesses.
            let label = if me { actor.head() } else { actor.label() };
            let Some(label) = label else { continue };
            let up = if at_feet { 0.0 } else { label };
            let Some(at) = self.project(feet + Vec3::Y * up) else {
                continue;
            };
            let (x, mut y) = ((at.x - 32.0).round() as i32, (at.y + 18.0).round() as i32);
            for kind in kinds {
                numbers::bar(painter, (x, y), kind, actor.fight.share(kind));
                y += 6;
            }
            let casting = actor.fight.casting.filter(|c| me || c.shown);
            if let Some(casting) = casting.filter(|_| actor.fight.state == Doing::Casts)
                && let Some(at) = self.project(feet + Vec3::Y * label)
            {
                let at = ((at.x - 32.0) as i32, (at.y + 12.0) as i32);
                numbers::cast_bar(painter, at, casting.elapsed / casting.total.max(1.0));
            }
            if let Some(share) = self.preparation().filter(|_| me)
                && let Some(at) = self.project(feet + Vec3::Y * label)
            {
                let at = ((at.x - 32.0) as i32, (at.y + 12.0) as i32);
                numbers::cast_bar(painter, at, share);
            }
        }
        self.draw_area(painter, tables);
        let right = turned(Vec2::X, self.camera.yaw());
        let right = Vec3::new(right.x, 0.0, right.y);
        let mut numbers = std::mem::take(&mut self.numbers);
        numbers.draw(
            painter,
            |id| self.stands_at(id),
            |at| self.project(at),
            right,
        );
        self.numbers = numbers;
    }

    /// The cells that a skill would hit.
    /// TODO: diamonds over the scene, which nothing hides; draw them on the ground once that is seen.
    fn draw_area(&self, painter: &mut Painter, tables: &Tables) {
        let (Some((_, ground)), Some(place)) = (self.hunt.choosing, &self.place) else {
            return;
        };
        let color = if ground { 0x40C0_0040 } else { 0x8000_40C0 };
        let map = &place.land.map;
        for (x, y) in self.aimed(self.target_under_mouse(), tables) {
            let (cx, cz) = map.centre((x, y));
            let corner = |i: f32, j: f32| {
                let (x, z) = (cx + i * 50.0, cz + j * 50.0);
                self.project(Vec3::new(x, map.ground(x, z), z))
            };
            let corners = [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)];
            let corners: Vec<_> = corners.iter().filter_map(|&(i, j)| corner(i, j)).collect();
            if corners.len() == 4 {
                numbers::area(painter, &corners, color);
            }
        }
    }

    /// Whether the player cannot walk now: in the middle of a blow, of a skill or of choosing (`0x914950`).
    pub(super) fn bound(&self) -> bool {
        let (fight, hunt) = (&self.own.fight, &self.hunt);
        fight.dead()
            || self.own.seat.is_some()
            || fight.state != Doing::Free
            || fight.swing != Swing::None
            || hunt.waiting
            || hunt.aim != Aim::None
    }

    /// The click that gives a skill or an item its target.
    pub(super) fn choose(&mut self, tables: &Tables) -> Vec<Vec<u8>> {
        let Some((wish, ground)) = self.hunt.choosing else {
            return Vec::new();
        };
        match ground {
            true => match self.pick() {
                Some(cell) => self.on_cell(wish, cell, tables),
                None => Vec::new(),
            },
            false => match self.target_under_mouse() {
                Some(target) => self.on_actor(wish, target, tables),
                None => Vec::new(),
            },
        }
    }

    /// Also the own character, which is behind all others.
    pub(super) fn target_under_mouse(&self) -> Option<u32> {
        self.under_mouse().or_else(|| {
            if !self.is_wanted(self.id, &self.own) {
                return None;
            }
            let place = self.place.as_ref()?;
            let (eye, walker) = (self.camera.eye(), &place.player.walker);
            let (at, turned) = (walker.position(&place.land.map), walker.rotation());
            let mut rays = self.rays().into_iter();
            let hit = rays.any(|way| self.own.hit(at, turned, eye, way));
            hit.then_some(self.id)
        })
    }

    /// A click on somebody who is not talked to.
    pub(super) fn click_on(&mut self, target: u32, tables: &Tables) -> Vec<Vec<u8>> {
        let clicked = Some((target, DOUBLE_CLICK_SECONDS));
        let last = std::mem::replace(&mut self.hunt.clicked, clicked);
        let twice = last.is_some_and(|(id, _)| id == target);
        self.hunt.held = true;
        self.attack(target, Some(twice), tables)
    }

    /// Somebody under the mouse, with whom one can do something.
    pub(super) fn can_be_clicked(&self, id: u32, actor: &Actor) -> bool {
        if !actor.visible() || actor.fight.aloof {
            return false;
        }
        if self.hunt.choosing.is_some() {
            return self.is_wanted(id, actor);
        }
        match actor.kind {
            Kind::Npc | Kind::Furniture => !actor.nameless,
            Kind::Monster { .. } => !actor.fight.dead(),
            Kind::Player | Kind::Pet => self.stands(id, actor) == Stands::Enemy,
        }
    }

    /// Whether what the player chooses for can be for somebody.
    fn is_wanted(&self, id: u32, actor: &Actor) -> bool {
        let Some((wish, false)) = self.hunt.choosing else {
            return false;
        };
        let skill = match wish {
            fight::Wish::Skill(id, level) => self.skills.get(&(id, level.max(1))).map(|s| s.flags),
            // TODO: the skill in a scroll does not say for whom it is, add that with its range.
            fight::Wish::Item(_) => None,
        };
        let ours = self.is_ours(id, actor);
        !matches!(actor.kind, Kind::Npc | Kind::Furniture)
            && fight::suits(skill, ours, self.stands(id, actor), &actor.fight)
    }
}
