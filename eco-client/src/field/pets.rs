//! The part of the map screen that is about partners and pets: whose they are, and those that only this client knows of: god
//! souls and partners that possess someone, who follow without the server.
//!
//! From eco.exe: a pet comes `0x8da2a0`, a god soul `0x53fc20`, `0x8dbc90` and `0x5402a0`, a partner that possesses `0x904c30`,
//! `0x540940`, `0x540780`, `0x540c00` and `0x540af0`, growth `0x856100`, out of sight `0x884660`.

use super::guests::machina;
use super::*;
use crate::cube_ui::{self, CUBE, CubeInfo};
use crate::custom_ui::{self, CUSTOM, Custom};
use crate::easy_ai::{EASY, EasyAi};
use crate::partner_ui::{AUTOMATIC, DETAIL, Detail};
use crate::partners::{self, Own};
use crate::social_ui::Choice;
use crate::talk_show;
use crate::talk_ui::{self, TALK, Talks};
use eco_assets::map::Map;
use eco_protocol::partner;
use eco_protocol::partner::Partner;
use glam::Quat;
use std::collections::HashMap;
use std::time::Instant;

/// Somebody gets off, or a follower comes, goes or jumps.
pub(super) const OFF: u32 = 8014;
const COMES: u32 = 4191;
const COMES_11: u32 = 5239;
const GROWS: u32 = 9913;
const LEVEL_UP: u32 = 9964;
const RANK_UP: u32 = 9960;
/// The union of partners; others are pets.
const PARTNER: u8 = 0x17;
/// Followers have the number of their player and this: a god soul, and partners by their place in the equipment.
const SOUL: u32 = 400_000;
const POSSESSING: [u32; 4] = [410_000, 420_000, 430_000, 440_000];
/// Between two looks around while a follower stands.
const LOOK_SECONDS: f32 = 0.5;

/// Rows of the menu, and one that the menu does not have.
const STATUS_ROW: u16 = 0x25;
const EASY_ROW: u16 = 0x26;
const CUSTOM_ROW: u16 = 0x27;
const TALK_ROW: u16 = 0x6FFF;

pub(super) const WINDOWS: [u16; 9] = [
    DETAIL,
    EASY,
    CUSTOM,
    custom_ui::WARNING,
    CUBE,
    cube_ui::SURE,
    cube_ui::REALLY,
    TALK,
    talk_ui::SURE,
];
/// Rows of the two lists of the custom window, and where the numbers of the second one start.
const PICK: u16 = 0x7000;
const PICK_MODE: u16 = 0x7010;
/// The same for the texts of the partner.
const PICK_TALK: u16 = 0x7020;
const PICK_CHANCE: u16 = 0x7030;
/// The places in the equipment that a partner can go into.
const PICK_PLACE: u16 = 0x7040;
/// Where the items of these places are worn.
const CONTAINERS: [u8; 4] = [14, 15, 10, 11];

type Cell = (i32, i32);

#[derive(Default)]
pub struct Pets {
    /// By their number: whose they are, and their union.
    keep: HashMap<u32, (u32, u8)>,
    /// By player: the item of the god soul, and partner, look and costume of those that possess it.
    souls: HashMap<u32, u32>,
    possessing: HashMap<u32, [[u32; 3]; 4]>,
    /// The item that is to possess the player.
    asks: u32,
    since: f32,
    /// All about the own partner, once the server has told it.
    pub data: Own,
    pub detail: Detail,
    pub easy: EasyAi,
    custom: Custom,
    pub cube: CubeInfo,
    pub talks: Talks,
    /// The partner that was worn in the last frame, and whether there was one.
    worn: Option<u32>,
    begun: bool,
    settings: Settings,
}

/// The options about partners. Each of the first three: 0 all, 1 none, 2 only the own ones.
#[derive(Default)]
struct Settings {
    balloons: i32,
    log: i32,
    possessing: i32,
    /// The small window opens with the partner.
    easy: bool,
}

/// Someone who has followers, as it is in this frame.
struct Owner {
    at: Vec3,
    turned: Quat,
    cell: Cell,
    degrees: i32,
    gait: Gait,
    seen: bool,
}

impl Pets {
    pub fn owner(&self, pet: u32) -> Option<u32> {
        self.keep.get(&pet).map(|(owner, _)| *owner)
    }

    /// The own pet, or partner.
    pub fn own(&self, me: u32) -> Option<u32> {
        let mut keep = self.keep.iter();
        keep.find(|(_, (owner, _))| *owner == me).map(|(id, _)| *id)
    }

    /// Whether this is a partner, and the own one.
    pub fn is_mine(&self, actor: u32, me: u32) -> bool {
        self.keep.get(&actor) == Some(&(me, PARTNER))
    }

    pub fn forget(&mut self, actor: u32) {
        self.keep.remove(&actor);
        self.souls.remove(&actor);
        self.possessing.remove(&actor);
    }

    /// Another map, which only the own followers come to.
    pub fn leave(&mut self, me: u32) {
        self.keep.clear();
        self.souls.retain(|id, _| *id == me);
        self.possessing.retain(|id, _| *id == me);
    }

    /// The followers that someone has. The own ones have packets of their own, and Lumeris tells of no soul here.
    pub fn see(&mut self, info: &Info, me: u32) {
        if info.soul > 0 {
            self.souls.insert(info.actor, info.soul);
        }
        if info.actor != me {
            self.possessing.insert(info.actor, info.partners);
        }
    }

    /// The motions of a creature that stands for a pet.
    pub fn set(&self, actor: u32, outfit: &Outfit, tables: &Tables) -> u32 {
        let picture = |i| outfit.pictures.get(i).copied().unwrap_or(0);
        match self.keep.get(&actor) {
            Some((_, union)) => tables.follower_set(*union == PARTNER, picture(0), picture(8)),
            None => tables.partner_set(picture(0)),
        }
    }

    /// Everyone that follows: number, player, look, scale and motions.
    fn followers(&self, tables: &Tables) -> Vec<(u32, u32, u32, f32, u32)> {
        let book = &tables.pets;
        let soul = |(player, item): (&u32, &u32)| {
            let (pict, scale, set) = book.soul(*item)?;
            Some((player.checked_add(SOUL)?, *player, pict, scale, set))
        };
        let one = |player: u32, place: usize, [id, pict, costume]: [u32; 3]| {
            let info = book.partner(id)?;
            let worn = tables.items.get(&costume).filter(|_| costume > 0);
            // What it wears counts if it is a look of its own (`0x540940`).
            let worn = worn.filter(|item| tables.creature(item.pict).is_some());
            let usual = if pict == 0 { info.pict } else { pict };
            let (pict, set) = worn.map_or((usual, info.set), |i| (i.pict, i.sets[0]));
            let scale = info.scale.unwrap_or(1.0);
            let id = player.checked_add(POSSESSING[place])?;
            Some((id, player, pict, scale, set))
        };
        let possessing = self.possessing.iter().flat_map(|(player, all)| {
            let all = all.iter().enumerate();
            all.filter_map(|(place, it)| one(*player, place, *it))
        });
        self.souls
            .iter()
            .filter_map(soul)
            .chain(possessing)
            .collect()
    }
}

/// Where a god soul goes: beside its player, and nearer if nobody can stand there (`0x5402a0`).
fn beside(owner: &Owner, free: impl Fn(Vec2) -> bool) -> Vec2 {
    let own = Vec2::new(owner.at.x, owner.at.z);
    let off = owner.turned * Vec3::new(50.0, 0.0, 50.0);
    let off = Vec2::new(off.x, off.z);
    let mut places = (0..=10).map(|i| (own + off * (1.0 - i as f32 * 0.1)).trunc());
    places.find(|at| free(*at)).unwrap_or(own)
}

/// The cell behind someone, or one beside that (`0x904c30`).
fn behind(owner: &Owner, free: impl Fn(Cell) -> bool) -> Cell {
    let (sin, cos) = (owner.degrees as f32).to_radians().sin_cos();
    let x = (owner.cell.0 as f32 + sin + 0.6) as i32;
    let y = (owner.cell.1 as f32 + 0.6 - cos) as i32;
    let mut places = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)]
        .map(|(a, b)| (x + a, y + b))
        .into_iter();
    places.find(|at| free(*at)).unwrap_or((x, y))
}

/// The cell that a partner goes to whose player is in `own`, when it was going to `at` (`0x540c00`).
fn trail(own: Cell, at: Cell, free: impl Fn(Cell) -> bool) -> Cell {
    // Two cells behind on every axis on which it is further away.
    let near = |own: i32, at: i32| {
        let way = own - at;
        if way.abs() > 2 {
            own - 2 * way.signum()
        } else {
            at
        }
    };
    let next = (near(own.0, at.0), near(own.1, at.1));
    if next != at && free(next) {
        return next;
    }
    let away = |a: Cell, b: Cell| ((a.0 - b.0).abs(), (a.1 - b.1).abs());
    let (x, y) = away(own, next);
    if free(next) && x.max(y) <= 1 {
        return next;
    }
    let side = |own: i32, at: i32| if at < own { 1 } else { -1 };
    let sides = (side(own.0, next.0), side(own.1, next.1));
    let around = (-2..=2).flat_map(|i| (-2..=2).map(move |j| (i, j)));
    let around = around.filter(|&step| step != (0, 0));
    let cells = around.map(|(i, j)| (own.0 + i * sides.0, own.1 + j * sides.1));
    let cost = |cell: &Cell| {
        let ((x, y), (a, b)) = (away(own, *cell), away(next, *cell));
        x.max(y).pow(2) + x.min(y) + a.max(b)
    };
    // The client looks at cells where its player or somebody else stands as if they were walls.
    cells.filter(|c| free(*c)).min_by_key(cost).unwrap_or(own)
}

impl Field {
    pub(super) fn hear_partner(&mut self, news: Partner, tables: &Tables) -> Vec<Action> {
        match news {
            Partner::Comes {
                actor,
                union,
                owner,
            } => {
                self.pets.keep.insert(actor, (owner, union));
                let Some((_, pet)) = self.others.get_mut(&actor) else {
                    return Vec::new();
                };
                if union == 10 {
                    pet.perform(188, true, 10, false, tables, &mut self.loader);
                }
                if owner == self.id && union != 0x11 {
                    let effect = if union == 0x0B { COMES_11 } else { COMES };
                    self.shows.effects.start(Start::on(effect, actor, GENERAL));
                }
            }
            Partner::Points { actor, left, most } => {
                if let Some((_, pet)) = self.others.get_mut(&actor) {
                    for i in 0..3 {
                        pet.fight.points[i] = left[i].into();
                        pet.fight.most[i] = most[i].into();
                    }
                }
            }
            Partner::Grown {
                pet,
                owner,
                kind,
                amount,
            } => {
                self.shows.effects.start(Start::on(GROWS, pet, GENERAL));
                if owner == self.id {
                    let line = self.texts.get(&format!("GAME_SMSG_PET_GROW{kind}"));
                    self.notice(line.replace("%d", &amount.to_string()));
                }
            }
            Partner::Soul { item, seconds } => {
                match item {
                    0 => self.pets.souls.remove(&self.id),
                    item => self.pets.souls.insert(self.id, item),
                };
                let line = self.company.boosts.soul(item, seconds, Instant::now());
                if let Some(line) = line {
                    self.notice(self.texts.get(line).to_owned());
                }
            }
            Partner::SoulOf { actor, item: 0 } => {
                self.pets.souls.remove(&actor);
            }
            Partner::SoulOf { actor, item } => {
                self.pets.souls.insert(actor, item);
            }
            news => {
                let deeds = self.hear_own(news, tables);
                return self.manage(deeds, tables);
            }
        }
        Vec::new()
    }

    /// A script takes the own pet out of sight, or brings it back; without one, what the player rides.
    pub(super) fn hide_pet(&mut self, on: bool) {
        let pet = self
            .pets
            .own(self.id)
            .and_then(|id| self.others.get_mut(&id));
        let pet = pet.map(|(_, actor)| actor);
        if let Some(pet) = pet.or(self.own.mount.as_deref_mut()) {
            pet.hidden = on;
        }
    }

    fn owner(&self, id: u32) -> Option<Owner> {
        let place = self.place.as_ref()?;
        let (walker, actor, gait, hidden) = match self.others.get(&id) {
            Some((walker, actor)) => (walker, actor, walker.gait.unwrap_or(Gait::Run), false),
            None if id == self.id => {
                let hidden = self.hidden || self.state == State::Appearing;
                (&place.player.walker, &self.own, place.player.gait, hidden)
            }
            None => return None,
        };
        let rides_unseen = actor.mount.as_ref().is_some_and(|m| m.hides_rider);
        Some(Owner {
            at: walker.position(&place.land.map),
            turned: walker.rotation(),
            cell: walker.cell(),
            degrees: walker.degrees(),
            gait,
            seen: actor.visible() && !actor.unseen && !hidden && !rides_unseen,
        })
    }

    /// Followers come, go and walk. The server knows nothing of them.
    pub(super) fn lead_pets(&mut self, dt: f32, tables: &Tables) {
        self.pets.since += dt;
        let looks = self.pets.since >= LOOK_SECONDS;
        if looks {
            self.pets.since = 0.0;
        }
        let wanted = self.pets.followers(tables);
        let gone = |(id, (_, actor)): (&u32, &(Walker, Actor))| {
            let same = |w: &(u32, u32, u32, f32, u32)| {
                w.0 == *id && actor.body == Some(Body::Creature(w.2))
            };
            let ours = (SOUL..POSSESSING[3] + 10_000).contains(id);
            (ours && !wanted.iter().any(same)).then_some(*id)
        };
        let gone: Vec<u32> = self.others.iter().filter_map(gone).collect();
        for id in gone {
            if let (Some((walker, actor)), Some(place)) = (self.others.remove(&id), &self.place)
                && !actor.hidden
            {
                self.puff(walker.position(&place.land.map));
            }
            self.shows.vanish(id);
        }
        for (id, player, pict, scale, set) in wanted {
            let Some(owner) = self.owner(player) else {
                continue;
            };
            let soul = id < POSSESSING[0];
            let partner = self
                .pets
                .keep
                .iter()
                .find(|(_, k)| **k == (player, PARTNER));
            let taken: Vec<Cell> = partner
                .map(|(id, _)| *id)
                .into_iter()
                .chain(POSSESSING.map(|n| n + player))
                .filter(|other| *other != id)
                .filter_map(|other| Some(self.others.get(&other)?.0.cell()))
                .collect();
            let Some(place) = &self.place else { return };
            let map: &Map = &place.land.map;
            let stands = |at: Vec2| map.stand(map.cell_at(at.x, at.y), true);
            let free =
                |cell: Cell| map.stand(cell, true) && cell != owner.cell && !taken.contains(&cell);
            let shown = soul
                || match self.pets.settings.possessing {
                    0 => true,
                    2 => player == self.id,
                    _ => false,
                };
            let hidden = !(owner.seen && shown);
            if let Some((walker, actor)) = self.others.get_mut(&id) {
                actor.hidden = hidden;
                if soul {
                    let (at, to) = (walker.position(map), beside(&owner, stands));
                    let far = Vec2::new(at.x, at.z).distance(to);
                    if far >= 1000.0 {
                        walker.put(map, to);
                        walker.face(owner.degrees);
                        self.puff(at.with_x(to.x).with_z(to.y));
                    } else if far > 0.1 {
                        let narrow = matches!(self.map / 1_000_000, 70 | 75);
                        let gait = if narrow { Gait::Walk } else { owner.gait };
                        walker.go(to, Some(gait), None);
                    } else if walker.gait.is_none() {
                        walker.face(owner.degrees);
                    }
                } else if looks || walker.gait.is_some() {
                    let now = walker.goal(map);
                    let next = trail(owner.cell, now, free);
                    if next != walker.cell() {
                        walker.go(map.centre(next).into(), Some(owner.gait), None);
                    }
                }
                continue;
            }
            let at = match soul {
                true => beside(&owner, stands),
                false => map.centre(behind(&owner, free)).into(),
            };
            let spot = Spot {
                cell: (0, 0),
                direction: 0,
            };
            let mut walker = Walker::new(map, spot);
            walker.put(map, at);
            walker.face(owner.degrees);
            let there = walker.position(map);
            let mut actor = Actor::new(Kind::Pet);
            (actor.scale, actor.set, actor.hidden) = (scale, set, hidden);
            (actor.nameless, actor.fight.aloof) = (true, true);
            actor.dress(Body::Creature(pict), tables, &mut self.loader);
            self.others.insert(id, (walker, actor));
            if !hidden {
                self.puff(there);
            }
        }
    }

    fn puff(&mut self, at: Vec3) {
        self.shows.effects.start(Start::at(OFF, at, GENERAL));
    }
}

impl Pets {
    /// From the settings, before a frame is drawn.
    pub fn follow(&mut self, options: &Options) {
        self.settings = Settings {
            balloons: options.named("PartnerTalkBlow"),
            log: options.named("PartnerTalkLog"),
            possessing: options.named("PartnerTrance"),
            easy: options.named("SimpleAiDraw") == 0,
        };
    }

    pub fn knows(&self, actor: u32) -> bool {
        self.keep.contains_key(&actor)
    }

    /// Whether what this one says shows in a balloon and in the chat (`0x883c40`, `0x882860`).
    pub fn heard(&self, actor: u32, me: u32) -> [bool; 2] {
        let shows = |setting| match setting {
            0 => true,
            2 => self.is_mine(actor, me),
            _ => false,
        };
        [self.settings.balloons, self.settings.log].map(|s| !self.knows(actor) || shows(s))
    }
}

/// The partner that is worn, its kind of item, and whether it is ridden.
fn partner_of(bag: &Bag, tables: &Tables) -> Option<(u32, u32, bool)> {
    let item = bag.worn(partners::PLACE)?;
    let class = tables.items.get(&item.kind)?.class;
    matches!(class, partners::PARTNER | partners::RIDE_PARTNER).then_some((
        item.id,
        item.kind,
        class == partners::RIDE_PARTNER,
    ))
}

impl Field {
    pub(super) fn rides(&self, tables: &Tables) -> bool {
        partner_of(&self.bag, tables).is_some_and(|(.., ridden)| ridden)
    }

    fn say_text(&self, name: &str) -> stock::Deed {
        stock::Deed::Line(self.texts.get(name).to_owned())
    }

    /// An effect on the own partner, or on the player who rides it.
    fn cheer(&mut self, effect: u32) {
        let own = self
            .pets
            .own(self.id)
            .filter(|id| self.pets.is_mine(*id, self.id));
        let on = own.unwrap_or(self.id);
        self.shows.effects.start(Start::on(effect, on, GENERAL));
    }

    /// Something about the own partner.
    fn hear_own(&mut self, news: Partner, tables: &Tables) -> Vec<stock::Deed> {
        let worn = partner_of(&self.bag, tables);
        let own = &mut self.pets.data;
        let mut deeds = Vec::new();
        match news {
            Partner::Basic(basic) => {
                let item = self.bag.get(basic.slot);
                let Some((before, kind)) = item.map(|i| (i.partner_level, i.kind)) else {
                    return deeds;
                };
                let (slot, level) = (basic.slot, basic.level);
                let tell = Carried::Partner(slot, level, u8::from(basic.reborn));
                self.bag.hear(tell);
                let place = self.bag.possessing.iter().position(|s| *s == slot);
                if let Some(place) = place {
                    if level > before {
                        let on = POSSESSING[place] + self.id;
                        self.shows.effects.start(Start::on(LEVEL_UP, on, GENERAL));
                    }
                    return deeds;
                }
                own.of(slot);
                (own.meal, own.effect) = (basic.meal as f32, basic.effect as f32);
                own.basic = *basic;
                self.pets.detail.news();
                let walks = worn.is_some_and(|(id, _, ridden)| id == slot && !ridden);
                if walks && self.desktop.places.was_open(EASY) {
                    self.pets.easy.open(&mut self.desktop, &self.texts);
                }
                if own.automatic && own.meal < 1.0 {
                    deeds.extend(own.feed(tables, &self.bag, &self.texts));
                }
                self.pets.talks.of(kind, self.id, tables);
                deeds.push(stock::Deed::Send(self.pets.talks.told()));
            }
            Partner::Values(slot, values) if !self.bag.possessing.contains(&slot) => {
                own.of(slot);
                own.values = values;
                self.pets.detail.news();
            }
            Partner::Preview(values) => self.pets.detail.previewed(values),
            Partner::Raised {
                result: 0,
                points,
                values,
            } => {
                let added = self.pets.detail.raised();
                for (growth, added) in own.basic.growth.iter_mut().zip(added) {
                    *growth = growth.saturating_add(added);
                }
                (own.basic.points, own.values) = (points, values);
            }
            Partner::Mode { mode, result } => {
                self.pets.easy.answered();
                if result == 0 {
                    own.basic.mode = mode;
                    deeds.push(self.say_text(&format!("GAME_SIMPLEAISETTINGWND_AISET{mode}")));
                }
            }
            Partner::Gear {
                item,
                place,
                result,
            } => {
                let Some(gear) = own.basic.gear.get_mut(usize::from(place)) else {
                    return deeds;
                };
                match result {
                    0 => *gear = item,
                    1 => *gear = 0,
                    n => deeds.push(self.say_text(&format!("GAME_PARTNER_EQUIP_ERR{n}"))),
                }
            }
            Partner::Experience {
                slot,
                level,
                experience,
            } if slot == own.basic.slot => {
                own.basic.experience = experience;
                let level = level.unwrap_or(own.basic.level);
                if level > std::mem::replace(&mut own.basic.level, level) {
                    self.cheer(LEVEL_UP);
                }
            }
            Partner::Rank { slot, rank, points } if slot == own.basic.slot => {
                (own.basic.rank, own.basic.points) = (rank, points);
                self.cheer(RANK_UP);
            }
            Partner::MealEffect(slot, seconds) if slot == own.basic.slot => {
                own.effect = seconds as f32;
            }
            Partner::Second(slot) if slot == own.basic.slot => own.basic.second = true,
            Partner::Lines(slot, lines) if slot == own.basic.slot => own.basic.lines = lines,
            Partner::Trust(slot, trust) if slot == own.basic.slot => own.basic.trust = trust,
            Partner::Snacks(mut snacks) => {
                tables.pets.sort(&mut snacks);
                own.snacks = snacks;
            }
            Partner::Snack {
                result: n @ ..0, ..
            } => {
                deeds.push(self.say_text(&format!("GAME_PARTNER_AUTOFOOD_CHG_ERR{n}")));
            }
            Partner::Snack { add, item, .. } => {
                own.snacks.retain(|kind| *kind != item);
                if add {
                    own.snacks.push(item);
                    tables.pets.sort(&mut own.snacks);
                }
            }
            Partner::Meal {
                result,
                slot,
                rate,
                meal,
                rank,
            } if slot == own.basic.slot => {
                (own.basic.rate, own.basic.rank, own.meal) = (rate, rank, meal as f32);
                match result {
                    ..0 => deeds.push(self.say_text(&format!("GAME_PARTNER_MEAL_ERR{result}"))),
                    0 => {}
                    _ if !own.automatic => {
                        let item = self.bag.get(slot);
                        let name = item.map(|i| stock::name(i, tables, &self.texts));
                        let line = self.texts.get("GAME_PARTNER_MEAL");
                        let line = line.replace("%s", &name.unwrap_or_default());
                        deeds.push(stock::Deed::Line(line));
                    }
                    _ if meal < 1 => deeds.extend(own.feed(tables, &self.bag, &self.texts)),
                    _ => {}
                }
            }
            Partner::Custom {
                result: result @ 0..,
                sheets,
                cubes,
            } => {
                let (desktop, texts) = (&mut self.desktop, &self.texts);
                let custom = &mut self.pets.custom;
                custom.told(*sheets, cubes, &tables.pets, desktop, texts);
                if result == 1 {
                    deeds.push(self.say_text("GAME_AICUSTOMSETTINGWND_SLOT_ADJUST"));
                }
            }
            Partner::CustomSaved(result) => {
                let end = match result {
                    0 => self.pets.custom.saved_page().to_string(),
                    _ => "_ERR".to_owned(),
                };
                deeds.push(self.say_text(&format!("GAME_AICUSTOMSETTINGWND_SLOT_SAVE{end}")));
            }
            // The server says a line of its own then, as anybody else does. It has neither voice nor sound: those are of
            // another window (`0x5773d0`).
            Partner::Talk { item, event } => {
                let text = self.pets.talks.say(item, event);
                let bad = text.is_some_and(|text| self.lists.forbids(text));
                if bad {
                    self.message = Some(self.texts.get("GAME_PARTNERTALKWND_SEND_NG").to_owned());
                }
                let text = text.map(|text| Some(text).filter(|t| !bad && !t.is_empty()));
                let answer = text.map(|text| partner::talk(item, event, text));
                deeds.extend(answer.map(stock::Deed::Send));
            }
            Partner::MotionRefused(n) => {
                deeds.push(self.say_text(&format!("GAME_PARTNERMOTION_ERROR{n}")));
            }
            Partner::Possesses {
                slot,
                place: place @ 0..4,
                costume,
            } => {
                let item = self.bag.get(slot);
                let row = item.and_then(|i| tables.items.get(&i.kind));
                let known = row.filter(|r| tables.pets.partner(r.pet).is_some());
                // The item may look like another partner.
                let look = item.and_then(|i| tables.items.get(&i.look));
                let look = look.and_then(|r| tables.pets.partner(r.pet));
                let pict = look.map_or(0, |i| i.pict);
                self.take_place(place as usize, slot, known.map(|r| [r.pet, pict, costume]));
            }
            Partner::Possesses { place: n @ ..0, .. } => {
                let n = -i32::from(n);
                deeds.push(self.say_text(&format!("GAME_SMSG_TRANCE_TRANCEERR{n}")));
            }
            Partner::Released(place @ 0..4) => self.take_place(place as usize, 0, None),
            Partner::Released(..0) => {
                deeds.push(self.say_text("GAME_SMSG_TRANCE_RELEASE_ERR-1"));
            }
            _ => {}
        }
        deeds
    }

    /// An own partner possesses the player there now, or none.
    pub(super) fn take_place(&mut self, place: usize, slot: u32, shown: Option<[u32; 3]>) {
        self.bag.possessing[place] = if shown.is_some() { slot } else { 0 };
        let all = self.pets.possessing.entry(self.id).or_default();
        all[place] = shown.unwrap_or_default();
    }

    /// What the windows of the partner do by themselves, and with items that are dropped there.
    pub(super) fn use_partner(&mut self, dt: f32, tables: &Tables) -> Vec<stock::Deed> {
        let worn = partner_of(&self.bag, tables);
        let id = worn.map(|(id, ..)| id);
        let walks = worn.is_some_and(|(.., ridden)| !ridden);
        let mut closed = None;
        if id != self.pets.worn || !self.pets.begun {
            self.desktop.close(DETAIL);
            // They would send for the wrong partner.
            for id in [custom_ui::WARNING, cube_ui::SURE, cube_ui::REALLY] {
                self.desktop.close(id);
            }
            if self.pets.cube.of_partner() {
                self.desktop.close(CUBE);
            }
            if id.is_some() && self.pets.begun {
                closed = custom_ui::close(&mut self.desktop);
                for id in [EASY, TALK, talk_ui::SURE] {
                    self.desktop.close(id);
                }
                if walks && self.pets.settings.easy {
                    self.pets.easy.open(&mut self.desktop, &self.texts);
                }
            }
            self.pets.data.of(id.unwrap_or(0));
            (self.pets.worn, self.pets.begun) = (id, true);
        }
        for id in [EASY, CUSTOM] {
            if let Some(window) = self.desktop.window(id) {
                window.hidden = !walks;
            }
        }
        let wearer = self.wearer();
        let Pets {
            data,
            detail,
            easy,
            custom,
            ..
        } = &mut self.pets;
        custom.update(dt);
        data.meal = (data.meal - dt).max(0.0);
        data.effect = (data.effect - dt).max(0.0);
        easy.update(dt);
        let shelf = Shelf {
            bag: &self.bag,
            stock: &mut self.stock,
            tables,
            texts: &self.texts,
            loader: &self.loader,
            wearer,
        };
        let mut deeds = detail.mouse(data, &mut self.desktop, &shelf);
        deeds.extend(detail.update(dt, data, &mut self.desktop));
        deeds.extend(custom.mouse(data, &mut self.desktop, &shelf));
        deeds.extend(closed);
        deeds
    }

    pub(super) fn partner_command(
        &mut self,
        (window, control): Command,
        tables: &Tables,
        text: &Text,
    ) -> Vec<Action> {
        if window == CUSTOM && matches!(control, custom_ui::KINDS | custom_ui::MODES) {
            let first = if control == custom_ui::KINDS {
                PICK
            } else {
                PICK_MODE
            };
            let rows = Custom::choices(control, &self.texts)
                .into_iter()
                .zip(first..);
            let rows = rows
                .map(|(line, row)| (line, crate::text::BROWN, Choice::Row(row)))
                .collect();
            self.company.ui.open_menu(rows, &mut self.desktop, text);
            return Vec::new();
        }
        if window == TALK && matches!(control, talk_ui::SITUATIONS | talk_ui::CHANCES) {
            let first = if control == talk_ui::CHANCES {
                PICK_CHANCE
            } else {
                PICK_TALK
            };
            let rows = self.pets.talks.choices(control, &self.texts, tables);
            let rows = rows.into_iter().map(|(line, n)| {
                let choice = Choice::Row(first + n.min(15));
                (line, crate::text::BROWN, choice)
            });
            let rows = rows.collect();
            self.company.ui.open_menu(rows, &mut self.desktop, text);
            return Vec::new();
        }
        if matches!(window, TALK | talk_ui::SURE) {
            let (desktop, texts) = (&mut self.desktop, &self.texts);
            let refused = match control {
                talk_ui::SAVE => Some("GAME_PARTNERTALKWND_SAVE_NG"),
                talk_show::TEST => Some("GAME_PARTNERTALKWND_TEST_NG"),
                _ => None,
            };
            let refused = refused.filter(|_| self.lists.forbids(&talk_ui::typed(desktop)));
            if let Some(refused) = refused {
                self.message = Some(texts.get(refused).to_owned());
                return Vec::new();
            }
            let used = (window, control);
            let deed = self.pets.talks.command(used, desktop, texts, tables, text);
            return self.manage(Vec::from_iter(deed), tables);
        }
        let wearer = self.wearer();
        let Pets {
            data,
            detail,
            easy,
            custom,
            cube,
            ..
        } = &mut self.pets;
        let shelf = Shelf {
            bag: &self.bag,
            stock: &mut self.stock,
            tables,
            texts: &self.texts,
            loader: &self.loader,
            wearer,
        };
        let desktop = &mut self.desktop;
        let deeds = match window {
            DETAIL if control == AUTOMATIC => {
                data.automatic = !data.automatic;
                match data.automatic && data.meal < 1.0 {
                    true => data.feed(tables, &self.bag, &self.texts),
                    false => Vec::new(),
                }
            }
            DETAIL => detail.command(control, data, desktop),
            EASY => Vec::from_iter(easy.command(control, data, desktop, &self.texts)),
            CUSTOM => {
                let skills = &self.skills;
                Vec::from_iter(custom.command(control, data, desktop, &shelf, skills, text))
            }
            custom_ui::WARNING => Vec::from_iter(custom.answered(control, data, desktop)),
            _ => {
                let used = (window, control);
                Vec::from_iter(cube.command(used, data.basic.slot, desktop, &shelf, text))
            }
        };
        self.manage(deeds, tables)
    }

    pub(super) fn prepare_partner(&mut self, tables: &Tables, painter: &Painter) {
        let level = self.me.levels.level;
        let level = (level, self.map / 10_000_000 == 11);
        let wearer = self.wearer();
        let Pets {
            data,
            detail,
            easy,
            custom,
            cube,
            ..
        } = &mut self.pets;
        let mut shelf = Shelf {
            bag: &self.bag,
            stock: &mut self.stock,
            tables,
            texts: &self.texts,
            loader: &self.loader,
            wearer,
        };
        detail.prepare(data, level, &mut self.desktop, &mut shelf, painter);
        easy.prepare(data, &mut self.desktop, &self.texts, painter);
        let (desktop, skills) = (&mut self.desktop, &self.skills);
        custom.prepare(data, desktop, &mut shelf, skills, painter);
        cube.prepare(desktop, &mut shelf, skills, painter);
        let seconds = data.effect;
        let worn = partner_of(&self.bag, tables);
        let actor = worn.and_then(|(.., ridden)| match ridden {
            true => Some(self.id),
            false => self.pets.own(self.id),
        });
        self.company.ui.recovers = actor.map(|actor| {
            let minutes = (seconds > 0.0).then(|| (seconds as u32).div_ceil(60).max(1) % 60);
            let value = minutes.map_or("--".to_owned(), |n| n.to_string());
            let value = self
                .texts
                .get("GAME_PARTNER_HEALTIME")
                .replace("%s", &value);
            let label = self.texts.get("GAME_PARTNER_HEALTIME_TAG").to_owned();
            (actor, minutes.is_some(), [label, value])
        });
    }

    /// `/simple_ai`
    pub(super) fn order_partner(&self, mode: u8, tables: &Tables) -> Vec<Action> {
        let worn = partner_of(&self.bag, tables).filter(|(.., ridden)| !ridden);
        let packet = worn.map(|(id, ..)| Action::Send(partner::set_mode(id, mode)));
        packet.into_iter().collect()
    }

    /// Does nothing if this partner has no such motion (`0x8c26b0`).
    pub(super) fn move_together(&self, n: u32, tables: &Tables) -> Vec<Action> {
        let worn = self.bag.worn(partners::PLACE);
        let can = worn.is_some_and(|item| tables.pets.together(item.kind, n));
        let packet = can.then(|| Action::Send(partner::motion(n)));
        packet.into_iter().collect()
    }

    /// The places for the partner in the item window (`0x742e30`).
    pub(super) fn offer_places(&mut self, tables: &Tables, text: &Text) {
        self.pets.asks = self.details.shown().map_or(0, |i| i.id);
        let can = CONTAINERS.map(|place| {
            let row = self.bag.worn(place).and_then(|i| tables.items.get(&i.kind));
            row.is_some_and(|r| !matches!(r.class, 0x41 | 0x42 | 0x6E | 0x6F))
        });
        // Whoever rides a machina needs no equipment to sit in.
        let (can, key) = match machina(&self.own) {
            true => ([true, true, true, false], "RIDE"),
            false => (can, "POSSESS"),
        };
        if can == [false; 4] {
            self.notice(self.texts.get("GAME_RMENU_POSSESS_ERR_NOEQUIP").to_owned());
            return;
        }
        let places = (0..4).filter(|n| can[*n]);
        let rows = places.map(|n| {
            let name = self.texts.get(&format!("GAME_{key}_PLACE_{n}"));
            let choice = Choice::Row(PICK_PLACE + n as u16);
            (name.to_owned(), crate::text::BROWN, choice)
        });
        let rows = rows.collect();
        self.company.ui.open_menu(rows, &mut self.desktop, text);
    }

    /// A row of the menu that opens a window of the partner. Gives whether it is one.
    pub(super) fn open_partner(
        &mut self,
        row: u16,
        tables: &Tables,
        text: &Text,
    ) -> Option<Vec<Action>> {
        if let Some(n) = row.checked_sub(PICK_PLACE) {
            let packet = partner::possess(self.pets.asks, n as u8);
            return Some(vec![Action::Send(packet)]);
        }
        if let Some(n) = row.checked_sub(PICK_TALK) {
            let (control, n) = match row.checked_sub(PICK_CHANCE) {
                Some(n) => (talk_ui::CHANCES, n),
                None => (talk_ui::SITUATIONS, n),
            };
            let (desktop, texts) = (&mut self.desktop, &self.texts);
            let talks = &mut self.pets.talks;
            talks.choose(control, n.into(), desktop, texts, tables, text);
            return Some(Vec::new());
        }
        if let Some(n) = row.checked_sub(PICK) {
            let (control, row) = match row.checked_sub(PICK_MODE) {
                Some(row) => (custom_ui::MODES, row),
                None => (custom_ui::KINDS, n),
            };
            let desktop = &mut self.desktop;
            self.pets.custom.choose(control, row.into(), desktop);
            return Some(Vec::new());
        }
        let title = match row {
            STATUS_ROW => "GAME_PARTNERDETAILWND_OPEN_ERR",
            EASY_ROW => "GAME_SIMPLEAISETTINGWND_OPEN_ERR",
            CUSTOM_ROW => "GAME_AICUSTOMSETTINGWND_OPEN_ERR",
            TALK_ROW => {
                let (desktop, texts) = (&mut self.desktop, &self.texts);
                self.pets.talks.open(desktop, texts, tables, text);
                return Some(Vec::new());
            }
            _ => return None,
        };
        let open = match row {
            STATUS_ROW => Some(DETAIL),
            EASY_ROW => Some(EASY),
            _ => None,
        };
        if open.is_some_and(|id| self.desktop.window(id).is_some_and(|w| !w.hidden)) {
            open.into_iter().for_each(|id| self.desktop.close(id));
            return Some(Vec::new());
        }
        if row == CUSTOM_ROW && self.desktop.window(CUSTOM).is_some_and(|w| !w.hidden) {
            let closed = custom_ui::close(&mut self.desktop);
            return Some(self.manage(closed, tables));
        }
        let refused = match (
            self.bag.worn(partners::PLACE),
            partner_of(&self.bag, tables),
        ) {
            _ if (self.look.race, self.look.form) == (3, 1) => title,
            (None, _) => "GAME_SHORTCUTTOOL_ERR_13",
            (_, None) => "GAME_SHORTCUTTOOL_ERR_14",
            (_, Some((.., true))) if row != STATUS_ROW => "GAME_SHORTCUTTOOL_ERR_15",
            _ => "",
        };
        if !refused.is_empty() {
            self.notice(self.texts.get(refused).to_owned());
            return Some(Vec::new());
        }
        let (desktop, texts) = (&mut self.desktop, &self.texts);
        match row {
            STATUS_ROW => self.pets.detail.toggle(desktop, texts),
            EASY_ROW => self.pets.easy.open(desktop, texts),
            _ => {
                return Some(vec![Action::Send(partner::open_custom(
                    self.pets.data.basic.slot,
                ))]);
            }
        }
        Some(Vec::new())
    }

    /// A cube has a window of its own. Gives whether this is one.
    pub(super) fn look_at_cube(
        &mut self,
        window: u16,
        item: Option<item::Item>,
        id: u32,
        tables: &Tables,
    ) -> bool {
        let cube = match (&item, window) {
            (_, CUSTOM) => Some(id & 0xFFFF),
            (Some(item), _) => tables.pets.cube_of(item.kind),
            _ => None,
        };
        if let Some(cube) = cube {
            let (desktop, texts) = (&mut self.desktop, &self.texts);
            self.pets.cube.show(cube, item, desktop, texts);
        }
        cube.is_some()
    }

    /// Pets and partners under the mouse.
    pub(super) fn pets_under_mouse(&self) -> Vec<u32> {
        let Some(place) = &self.place else {
            return Vec::new();
        };
        let (map, eye, [way, ..]) = (&place.land.map, self.camera.eye(), self.rays());
        let under = |(id, (walker, actor)): (&u32, &(Walker, Actor))| {
            let known = self.pets.knows(*id) && !actor.hidden;
            (known && actor.hit(walker.position(map), walker.rotation(), eye, way)).then_some(*id)
        };
        self.others.iter().filter_map(under).collect()
    }

    /// `0x918ae0` for the own partner, `0x918030` for the others.
    pub(super) fn pet_menu(&mut self, actor: u32, text: &Text) {
        if self.own.fight.words[0] & fight::OUT_OF_BODY != 0 {
            return;
        }
        let mut rows = vec![("GAME_RMENU_DISPDATA", Choice::Panel(actor))];
        if self.pets.is_mine(actor, self.id) {
            rows.extend([
                ("GAME_RMENU_MYPARTNER_STATUS", Choice::Row(STATUS_ROW)),
                ("GAME_RMENU_MYPARTNER_SIMPLE", Choice::Row(EASY_ROW)),
                ("GAME_RMENU_MYPARTNER_CUSTOM", Choice::Row(CUSTOM_ROW)),
            ]);
            if self.pets.talks.any() {
                rows.push(("GAME_RMENU_MYPARTNER_TALK", Choice::Row(TALK_ROW)));
            }
        }
        let rows = social_ui::SocialUi::rows(&self.texts, rows);
        self.company.ui.open_menu(rows, &mut self.desktop, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner(cell: Cell, degrees: i32) -> Owner {
        Owner {
            at: Vec3::new(1000.0, 0.0, 1000.0),
            turned: Quat::IDENTITY,
            cell,
            degrees,
            gait: Gait::Run,
            seen: true,
        }
    }

    #[test]
    fn where_followers_go() {
        let own = owner((10, 10), 0);
        assert_eq!(beside(&own, |_| true), Vec2::new(1050.0, 1050.0));
        assert_eq!(beside(&own, |at| at.x < 1040.0), Vec2::new(1035.0, 1035.0));
        assert_eq!(beside(&own, |_| false), Vec2::new(1000.0, 1000.0));

        assert_eq!(behind(&own, |_| true), (10, 9));
        assert_eq!(behind(&owner((10, 10), 90), |_| true), (11, 10));
        assert_eq!(behind(&own, |c| c != (10, 9)), (11, 9));

        // Near enough it stays, further away it comes two cells near.
        assert_eq!(trail((10, 10), (10, 9), |_| true), (10, 9));
        assert_eq!(trail((15, 10), (10, 10), |_| true), (13, 10));
        // Two away is not near: the best cell is beside the player, on this side.
        let to = trail((12, 10), (10, 10), |c| c != (12, 10));
        assert_eq!(to, (11, 10));
        assert_eq!(trail((12, 10), (10, 10), |_| false), (12, 10));
    }
}
