//! The part of the map screen that is about shops of players, golems, and bonds.
//!
//! From eco.exe: a golem in the map `0x8d6800`, going to one `0x912800`, its menu `0x916a30`, its title `0x8dfe30`, the own golem and leaving `0x68e700` and `0x921a50`.

use super::*;
use crate::arena;
use crate::golem::{self, Stands};
use crate::recycle;
use crate::stall;
use eco_protocol::bond::Bond;
use eco_protocol::stall::{Golem, Stall, visit, visit_golem};

/// How near one has to be to a golem.
const REACH: i32 = 3;

impl Field {
    pub(super) fn hear_stall(&mut self, news: Stall, tables: &Tables) -> Vec<Action> {
        if let Stall::Golem(golem) = news {
            self.put_golem(*golem, tables);
            return Vec::new();
        }
        let title = match news {
            Stall::Opens(seller) => {
                let shop = self.company.shop_of(seller);
                Some(shop.map_or(String::new(), |s| s.to_owned()))
            }
            Stall::GolemOpens(seller) => self.golems.all.get(&seller).map(|g| g.title.clone()),
            _ => None,
        };
        let (bag, desktop, texts) = (&self.bag, &mut self.desktop, &self.texts);
        let deeds = match news {
            Stall::GolemSetUp {
                buys: false,
                result: 0..,
                golem,
                ref title,
                ..
            } => {
                let golem = Some(golem);
                self.stalls
                    .open_setting(golem, title, bag, desktop, texts, tables)
            }
            Stall::GolemSetUp {
                buys: false,
                result,
                ..
            } => self.golems.refused(result, texts),
            news => {
                let mut deeds = self.stalls.hear(&news, title, bag, desktop, texts, tables);
                deeds.extend(self.golems.hear(news, bag, desktop, texts, tables));
                deeds
            }
        };
        self.manage(deeds, tables)
    }

    fn put_golem(&mut self, golem: Golem, tables: &Tables) {
        let Some(place) = &self.place else { return };
        let mut walker = Walker::new(&place.land.map, golem.spot);
        if golem.speed > 0 {
            walker.speed = golem.speed.into();
        }
        let mut someone = Actor::new(Kind::Pet);
        someone.name = golem.name;
        someone.set = tables.partner_set(golem.pict);
        someone.dress(Body::Creature(golem.pict), tables, &mut self.loader);
        self.others.insert(golem.actor, (walker, someone));
        let title = if self.hud.forbids(&golem.title) {
            String::new()
        } else {
            golem.title
        };
        let job = golem.job;
        self.golems.all.insert(golem.actor, Stands { job, title });
    }

    pub(super) fn golem_under_mouse(&self) -> Option<u32> {
        let map = &self.place.as_ref()?.land.map;
        let (eye, [way, ..]) = (self.camera.eye(), self.rays());
        let there = self
            .golems
            .all
            .keys()
            .filter_map(|id| Some((id, self.others.get(id)?)));
        let hit = there.filter(|(_, (walker, actor))| {
            actor.hit(walker.position(map), walker.rotation(), eye, way)
        });
        let away = |walker: &Walker| walker.position(map).distance(eye);
        let nearest = hit.min_by(|(_, a), (_, b)| away(&a.0).total_cmp(&away(&b.0)));
        nearest.map(|(id, _)| *id)
    }

    /// Whether no event, trade, skill or item keeps the character busy, it possesses nobody and is not dead (`0x913b20`, `0x9139b0`).
    pub(super) fn may_deal(&self) -> bool {
        self.event.can_start()
            && !self.trade.open()
            && self.own.seat.is_none()
            && self.own.fight.state == fight::State::Free
            && self.own.fight.words[0] & fight::OUT_OF_BODY == 0
    }

    /// Opens what a golem sells or buys, or goes there first.
    pub(super) fn visit_golem(&mut self, golem: u32) -> Vec<Vec<u8>> {
        // It is chosen, and nobody is fought any more.
        (self.hunt.lock, self.hunt.order) = (false, Order::None);
        self.hunt.target = Some(golem);
        if !self.may_deal()
            || self
                .golems
                .all
                .get(&golem)
                .is_none_or(|g| g.row().is_none())
        {
            return Vec::new();
        }
        let (Some(place), Some((walker, _))) = (&mut self.place, self.others.get(&golem)) else {
            return Vec::new();
        };
        let map = &place.land.map;
        let (own, there) = (place.player.walker.cell(), walker.cell());
        if (own.0 - there.0).abs().max((own.1 - there.1).abs()) <= REACH {
            let mut packets: Vec<_> = place.player.stay(map).into_iter().collect();
            packets.extend(place.player.turn_to(walker.position(map), map));
            packets.push(visit_golem(golem));
            return packets;
        }
        if let Some(cell) = fight::approach(map, own, there, REACH) {
            place.player.go(map.centre(cell).into());
            self.hunt.order = Order::Golem(golem);
        }
        Vec::new()
    }

    /// Two clicks on a player with a shop (`0x91c540`).
    pub(super) fn visit_stall(&mut self) -> Option<Vec<u8>> {
        let clicked = self.people_under_mouse();
        let id = *clicked
            .iter()
            .find(|&&id| id != self.id && self.company.shop_of(id).is_some())?;
        // `0x8e5020`: an enemy sells nothing.
        let one = self.others.get(&id);
        if one.is_some_and(|(_, one)| self.stands(id, one) == arena::Stands::Enemy) {
            return None;
        }
        let last = self.hunt.clicked.replace((id, DOUBLE_CLICK_SECONDS));
        (last.is_some_and(|(before, _)| before == id) && self.may_deal()).then(|| visit(id))
    }

    /// `control` is in one of these windows if this gives something.
    pub(super) fn use_stalls(&mut self, used: Command, tables: &Tables) -> Option<Vec<Action>> {
        let (bag, desktop, texts) = (&self.bag, &mut self.desktop, &self.texts);
        let deeds = if stall::WINDOWS.contains(&used.0) {
            self.stalls.command(used, desktop, bag, texts)
        } else if golem::WINDOWS.contains(&used.0) {
            self.golems.command(used, desktop, bag, texts)
        } else {
            return None;
        };
        if let Some(ordered) = self.stalls.ordered.take() {
            self.golems.ordered = ordered;
        }
        Some(self.manage(deeds, tables))
    }

    /// So many of an item go from one side of a window to the other.
    pub(super) fn carry_goods(
        &mut self,
        way: (u16, bool),
        id: u32,
        n: u16,
        tables: &Tables,
    ) -> Option<stock::Deed> {
        if way.0 == crate::garden_ui::STORE {
            return self
                .garden
                .carry(way.1, id, n, (&self.bag, &self.texts), tables);
        }
        if stall::WINDOWS.contains(&way.0) {
            self.stalls
                .carry(way, id, n, &self.bag, tables, &self.texts);
            return None;
        }
        if way.0 == recycle::DELIVERY {
            self.wars.recycling.carry(id, way.1, n, &self.bag);
            return None;
        }
        self.golems.carry(way, id, n, &self.bag, &self.texts)
    }

    /// Titles of golems, under the windows.
    pub(super) fn draw_golems(&self, painter: &mut Painter, one_only: bool) {
        let Some(place) = &self.place else { return };
        let lit = one_only.then(|| self.golem_under_mouse());
        for (id, golem) in &self.golems.all {
            let Some((walker, someone)) = self.others.get(id) else {
                continue;
            };
            if golem.title.is_empty()
                || lit.is_some_and(|lit| lit != Some(*id))
                || someone.label().is_none()
            {
                continue;
            }
            let height = company::SIGN_HEIGHT * someone.scale;
            let at = self.project(walker.position(&place.land.map) + Vec3::Y * height);
            if let Some(at) = at {
                let at = (at.x as i32, at.y as i32);
                balloon::draw_title(painter, at, &golem.title, golem.color());
            }
        }
    }

    pub(super) fn hear_bond(&mut self, bond: Bond) {
        let circle = &mut self.company.circle;
        for line in circle.bonds.hear(bond, circle.me, &self.texts) {
            self.notice(line);
        }
    }

    /// The answer to leaving. Only the last refusal calls it off.
    pub(super) fn may_leave(&mut self, answer: i8) -> Option<Action> {
        if let n @ (1..=5 | 11..=13) = -i32::from(answer) {
            let key = format!("GAME_SMSG_LOGOUT_GOLEMERR{n}");
            self.notice(self.texts.get(&key).to_owned());
        }
        if answer == -13 {
            self.own.rest();
            return Some(self.stay());
        }
        self.leaving = Some(LEAVE_SECONDS);
        None
    }
}
