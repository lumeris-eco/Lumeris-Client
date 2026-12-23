//! Players who sit in an item that another one wears, or in one of their own on the ground.
//!
//! From eco.exe: beginning and end `0x86c2b0` and `0x86c700`, being carried `0x905ab0`, who is there already `0x8d9e90`, whether one may `0x914d70`,
//! menus `0x916fe0`, `0x9179a0`, `0x918100`, `0x91d590`, `0x91e760` and `0x91f750`, the equipment window `0x6c1310` and `0x6c01e0`, places `0x8c9de0`,
//! the guide `0x8f33a0`, `0x8d3620` and `0x8ce0a0`, the time before it begins `0x86cca0` and `0x8e24f0`.
//!
//! Partners can sit in an item too: what they send and where they walk is in `pets.rs`, here they count as guests.

use super::combat::{find, someone};
use super::*;
use crate::actor::ride::Perch;
use crate::effect::MODEL;
use crate::guest_ui::{self, GuestUi};
use crate::hud::wrap;
use crate::social::Stance;
use crate::social_ui::{Choice, POPUP};
use crate::text::BROWN;
use crate::ui::{Kind as Look, Sprite};
use eco_protocol::partner;
use eco_protocol::possession::{Seat, possess, release};

/// By place: where the item is worn, and which part of the look it is.
const WORN: [u8; 4] = [14, 15, 10, 11];
const PARTS: [usize; 4] = [8, 9, 4, 5];
/// Around the item that the player is guided to, and what points there.
const GUIDED: u32 = 1601;
const POINTER: u32 = 9959;
/// By place: how far to the right of the host, as the camera sees it, a guest speaks, and how high (`0xb7da9c`).
const MOUTHS: [(f32, f32); 4] = [
    (-100.0, 112.0),
    (100.0, 112.0),
    (100.0, 48.0),
    (-100.0, 48.0),
];
/// Of the second word: it gets ready to possess.
const PREPARES: u32 = 0x1000;
/// A skill with this is not for whoever possesses, and with that not for whoever is possessed (`0x9200f0`).
const NOT_INSIDE: u32 = 0x800;
const NOT_POSSESSED: u32 = 0x1000;

/// A row of a menu about possession.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// Oneself, or the catalogue.
    Lock,
    /// To leave, or the catalogue.
    Unlock,
    /// The places of somebody that have something in them to sit in.
    Places(u32),
    /// The own places that somebody sits in.
    Guests,
    Ask(u32, u8),
    Leave,
    Free(u8),
    Catalogue,
    /// A place for the catalogue.
    Show(u8),
}

#[derive(Default)]
pub struct Guests {
    pub ui: GuestUi,
    /// Who sits in the own items, by place.
    taken: [Option<u32>; 4],
    /// What they have written at their item.
    words: [String; 4],
    /// The last item that the player wanted to pick up.
    took: Option<u32>,
    /// Which item is marked as the one that the player is guided to, and by what.
    marked: Option<(u32, u32)>,
    pointer: Option<u32>,
    /// Milliseconds that a possession takes to begin, and how many have passed.
    prepares: (u32, f32),
}

/// The place that an item of this type is for.
fn place_of(class: u8) -> Option<usize> {
    Some(match class {
        0x39 | 0x51 => 2,
        0x3A | 0x40 | 0x42 | 0x66 | 0x6B => 1,
        0x3B | 0x44 | 0x4B | 0x4C | 0x4E | 0x4F => 3,
        0x41 | 0x5D..=0x65 | 0x67..=0x6A | 0x6C..=0x75 => 0,
        _ => return None,
    })
}

/// Which place of the equipment window shows a guest: a bow lies on the left.
fn marked(place: usize, bow: bool) -> Option<u8> {
    match (place, bow) {
        (0, true) => Some(15),
        _ => WORN.get(place).copied(),
    }
}

/// Whether what was dragged there is still for a guest: only the order in the bag, and the shortcuts.
fn harmless(drop: &crate::ui::Drop) -> bool {
    drop.from != stock::EQUIPMENT && !matches!(drop.to, None | Some((stock::EQUIPMENT, _)))
}

pub(super) fn machina(actor: &Actor) -> bool {
    matches!(&actor.body, Some(Body::Person(look, _)) if (look.race, look.form) == (3, 1))
}

impl Field {
    /// What a DEM turns into (`0x817970`).
    pub(super) fn other_form(&self) -> Option<u8> {
        (self.look.race == 3).then_some(u8::from(self.look.form == 0))
    }

    /// It possesses something of its own, which waits on the ground.
    pub(super) fn waits(&self) -> bool {
        self.own.seat.is_some_and(|s| s.host == self.id)
    }

    /// Whether somebody is in the first places of the own machine (`0x6c1d80`).
    pub(super) fn riders(&self) -> [bool; 3] {
        let taken = &self.guests.taken;
        [0, 1, 2].map(|n| machina(&self.own) && taken[n].is_some())
    }

    /// Somebody possesses the own character, or an own partner does (`0x53c590`).
    fn possessed(&self) -> bool {
        self.guests.taken.iter().any(Option::is_some) || self.bag.possessing != [0; 4]
    }

    /// Where somebody sits from now on.
    pub(super) fn sit(&mut self, guest: u32, seat: Option<Seat>) {
        let me = guest == self.id;
        for taken in &mut self.guests.taken {
            taken.take_if(|id| *id == guest);
        }
        if let Some(seat) = seat.filter(|s| s.host == self.id && !me)
            && let Some(taken) = self.guests.taken.get_mut(usize::from(seat.place))
        {
            *taken = Some(guest);
        }
        let actor = match self.others.get_mut(&guest) {
            _ if me => &mut self.own,
            Some((_, actor)) => actor,
            None => return,
        };
        actor.seat = seat;
        if let Some((walker, _)) = someone!(self, guest).filter(|_| seat.is_some()) {
            walker.stop();
        }
        if me && seat.is_some() {
            (self.hunt.order, self.hunt.lock) = (fight::Order::None, false);
        }
    }

    pub(super) fn possession(&mut self, news: Possession) -> Vec<Action> {
        match news {
            Possession::Is { guest, seat } => self.sit(guest, seat),
            Possession::Begins { guest, seat } => self.sit(guest, Some(seat)),
            Possession::Refused(-99) => {}
            Possession::Refused(n) => {
                let key = format!("GAME_SMSG_TRANCE_TRANCEERR{}", -i32::from(n));
                let line = self.texts.get(&key).to_owned();
                if !line.is_empty() && line != key {
                    self.notice(line);
                }
            }
            Possession::Ends {
                guest,
                seat,
                cell,
                direction,
            } => {
                let place = usize::from(seat.place);
                if seat.host == self.id && place < 4 {
                    self.guests.words[place].clear();
                    if self.guests.taken[place].take().is_some() {
                        let (line, name) = match machina(&self.own) {
                            true => ("GAME_LOG_REMOVE_RIDE", "GAME_RIDE_PLACE"),
                            false => ("GAME_LOG_REMOVE_POSSESS_EQUIP", "GAME_POSSESS_PLACE"),
                        };
                        let name = self.texts.get(&format!("{name}_{place}"));
                        self.notice(self.texts.get(line).replace("%s", name));
                    }
                }
                self.sit(guest, None);
                let map = self
                    .place
                    .as_ref()
                    .map(|p| p.land.map.centre((cell.0.into(), cell.1.into())));
                if let Some(at) = map
                    && guest == self.id
                    && let Some(place) = &mut self.place
                {
                    place.player.walker.put(&place.land.map, at.into());
                    place.player.walker.face(degrees(direction.into()));
                } else if let Some(at) = map
                    && let Some((walker, _)) = self.others.get_mut(&guest)
                    && let Some(place) = &self.place
                {
                    walker.put(&place.land.map, at.into());
                    walker.face(degrees(direction.into()));
                }
            }
            Possession::Row {
                ground,
                comment,
                item,
            } => self.guests.ui.row(ground, comment, *item),
            Possession::Page(page) => self.guests.ui.page(page),
            Possession::About(about) => {
                let cell = (about.cell.0.into(), about.cell.1.into());
                self.hud.ping(cell, &self.loader);
                self.guests.ui.tell(*about, &mut self.desktop, &self.texts);
            }
            Possession::Unknown(n) => {
                self.guests.ui.forget(&mut self.desktop);
                let text = self.texts.get(&format!("GAME_TRANSSTATUSWND_ERR{n}"));
                match n {
                    -1 => self.message = Some(text.to_owned()),
                    -2 => self.notice(text.to_owned()),
                    _ => {}
                }
            }
            Possession::Prepares(time) => self.guests.prepares = (time, 0.0),
        }
        Vec::new()
    }

    /// The guided item is gone: with the player, it has led there.
    pub(super) fn guided_there(&mut self, id: u32) {
        let guided = self.guests.ui.about.as_ref().map(|a| a.ground);
        if guided == Some(id) && self.guests.took == Some(id) {
            self.guests.ui.close(&mut self.desktop);
        }
    }

    /// Guests are where their hosts are. Whoever is not known has not moved.
    pub(super) fn carry(&mut self, tables: &Tables) {
        // Nobody says so when a guest is gone from the map.
        let (me, others) = (self.id, &self.others);
        let sits = |id: &u32| {
            others
                .get(id)
                .is_some_and(|(_, a)| a.seat.is_some_and(|s| s.host == me))
        };
        for taken in &mut self.guests.taken {
            *taken = taken.filter(sits);
        }
        let Some(place) = &mut self.place else { return };
        let player = &mut place.player.walker;
        if let Some(seat) = self.own.seat
            && let Some((host, _)) = self.others.get(&seat.host)
        {
            player.ride(host);
        }
        let seats = self.others.iter();
        let seats = seats.filter_map(|(&id, (_, a))| Some((id, a.seat?.host)));
        for (guest, host) in seats
            .filter(|(guest, host)| guest != host)
            .collect::<Vec<_>>()
        {
            let host = match self.others.get(&host) {
                _ if host == self.id => player.clone(),
                Some((walker, _)) => walker.clone(),
                None => continue,
            };
            if let Some((walker, _)) = self.others.get_mut(&guest) {
                walker.ride(&host);
            }
        }
        self.show_guests(tables);
    }

    fn who(&self, id: u32) -> Option<(&Walker, &Actor)> {
        if id == self.id {
            return Some((&self.place.as_ref()?.player.walker, &self.own));
        }
        self.others.get(&id).map(|(walker, actor)| (walker, actor))
    }

    /// Who is seen while they possess, and where. A pet shares it with its player.
    fn show_guests(&mut self, tables: &Tables) {
        let Some(place) = &self.place else { return };
        let (me, map) = (self.id, &place.land.map);
        // Unseen, half there, and its seat.
        let look = |id: u32| -> (bool, bool, Option<Perch>) {
            let Some(seat) = self.who(id).and_then(|(_, actor)| actor.seat) else {
                return (false, false, None);
            };
            if seat.host == id {
                return (id != me, id == me, None);
            }
            let perch = self.who(seat.host).and_then(|(walker, host)| {
                let at = (walker.position(map), walker.rotation());
                host.perch(seat.place, at, walker.gait, tables)
            });
            (perch.is_none(), false, perch)
        };
        let all = self.others.keys().copied().chain([me]);
        let all = all.map(|id| match self.pets.owner(id).map(look) {
            Some((unseen, veiled, _)) => (id, (unseen, veiled, None)),
            None => (id, look(id)),
        });
        for (id, (unseen, veiled, perch)) in all.collect::<Vec<_>>() {
            let actor = match self.others.get_mut(&id) {
                _ if id == me => &mut self.own,
                Some((_, actor)) => actor,
                None => continue,
            };
            if unseen && !actor.unseen {
                // What shines on it comes back when it is seen again.
                actor.wear_again();
                self.shows.effects.stop_of(id, MODEL);
            }
            (actor.unseen, actor.veiled) = (unseen, veiled);
            actor.sit_on(perch, tables, &mut self.loader);
        }
    }

    /// Where somebody speaks, from its `feet`: a guest beside the host or over its seat, everybody else, also at an item of its own, `usual` high.
    pub(super) fn mouth(&self, id: u32, actor: &Actor, feet: Vec3, usual: f32) -> Vec3 {
        // Of a seat the height does not count.
        let over = |seat: glam::Mat4, up| (seat.w_axis.truncate() - feet).with_y(up);
        if let Some(perch) = &actor.perch {
            return over(perch.seat, usual);
        }
        let seat = actor.seat.filter(|s| s.host != id);
        let Some(&(aside, up)) = seat.and_then(|s| MOUTHS.get(usize::from(s.place))) else {
            return Vec3::Y * usual;
        };
        let right = turned(Vec2::X, self.camera.yaw()) * aside;
        let saddle = seat.and_then(|seat| {
            let (walker, host) = self.who(seat.host)?;
            let mount = host.mount.as_ref()?;
            mount.bone(feet, walker.rotation(), b"s_chara")
        });
        saddle.map_or(Vec3::Y * up, |s| over(s, up)) + Vec3::new(right.x, 0.0, right.y)
    }

    /// Items that a guest may not touch are let go of, and only the use of one is left.
    pub(super) fn keep_hands_off(&mut self, tables: &Tables) {
        if self.own.seat.is_none() {
            return;
        }
        let bag = &self.bag;
        let worn = |id| bag.get(id).and_then(|i| tables.items.get(&i.kind));
        self.desktop.twice.take_if(|(window, id)| {
            let of_items = matches!(*window, stock::ITEMS | bar::WINDOW);
            let wearable = worn(*id).is_some_and(|row| stock::wearable(row.class));
            *window == stock::EQUIPMENT || of_items && wearable
        });
        let own = |from| matches!(from, stock::ITEMS | stock::EQUIPMENT);
        self.desktop
            .dropped
            .take_if(|d| own(d.from) && !harmless(d));
    }

    /// Why a skill with these flags cannot be used now.
    pub(super) fn not_as_guest(&self, flags: u32) -> Option<&'static str> {
        match () {
            _ if self.own.seat.is_some() && flags & NOT_INSIDE != 0 => {
                Some("GAME_SMSG_SKILL_USEERR25")
            }
            _ if self.possessed() && flags & NOT_POSSESSED != 0 => Some("GAME_SMSG_SKILL_USEERR49"),
            _ => None,
        }
    }

    /// The word at an item is kept when it is picked up, unless somebody is in that place.
    pub(super) fn keep_word(&mut self, id: u32, tables: &Tables) {
        self.guests.took = Some(id);
        let Some((kind, word)) = self.ground.word(id) else {
            return;
        };
        let place = tables.items.get(&kind).and_then(|row| place_of(row.class));
        if let Some(place) = place.filter(|&p| self.guests.taken[p].is_none()) {
            self.guests.words[place] = word.to_owned();
        }
    }

    /// Without the test for being thrown back, which this client does not know of.
    fn may_possess(&mut self) -> bool {
        if !self.event.can_start() || self.own.seat.is_some() || self.own.fight.dead() {
            return false;
        }
        // It is said again every time.
        self.hunt.told = false;
        let words = self.own.fight.words;
        !self.overloaded() && words[0] & 0x2001CE == 0 && words[1] & 0x100 == 0
    }

    /// The rows about possession in the menu of somebody.
    pub(super) fn stance(&self, actor: u32) -> Stance {
        let mut rows = Vec::new();
        let inside = self.own.seat.is_some();
        let dem = self.look.race == 3;
        if actor == self.id {
            if !dem && !inside {
                rows.push(("GAME_RMENU_POSSESS_LOCK_MENU", Row::Lock));
            }
            if self.possessed() {
                rows.push(("GAME_RMENU_POSSESS_REMOVE", Row::Guests));
            }
            if inside {
                rows.push(("GAME_RMENU_POSSESS_UNLOCK_MENU", Row::Unlock));
            }
        }
        let host = self.own.seat.is_some_and(|s| s.host == actor) && actor != self.id;
        if let Some((_, other)) = self.others.get(&actor) {
            match machina(other) {
                true if host => rows.push(("GAME_RMENU_POSSESS_UNLOCK", Row::Leave)),
                false if host => rows.push(("GAME_RMENU_POSSESS_UNLOCK_MENU", Row::Unlock)),
                false if inside || dem || self.is_blocked(actor) => {}
                _ => rows.push(("GAME_RMENU_POSSESS_LOCK_OTHER", Row::Places(actor))),
            }
        }
        Stance { rows, inside, host }
    }

    /// The rows of the menu at the bottom that do not show now. Those about lists that are not here have nothing in them.
    pub(super) fn no_rows(&self, tables: &Tables) -> Vec<u16> {
        let inside = self.own.seat.is_some();
        let circle = &self.company.circle;
        let trades = matches!(self.me.job, 0x6F | 0x71 | 0x73 | 0x75);
        let mapped = matches!(self.map / 10_000_000, 1 | 6 | 8) && self.hud.has_map();
        let hidden = [
            (
                menu::POSSESS,
                inside || self.possessed() || self.look.race == 3,
            ),
            (menu::LEAVE, !inside),
            (menu::FREE, !self.possessed()),
            (menu::OWN_SHOP, !trades),
            (menu::RING, circle.ring.is_none()),
            (menu::MASTER, !circle.bonds.bound(circle.me)),
            (menu::AUTORUN, !journey::on_map(self.map, tables)),
            (menu::WORLD_MAP, !mapped),
            (menu::PARTY_TALK, true),
            (menu::RELEASE, true),
            (menu::ROOM, true),
        ];
        let hidden = hidden.into_iter().filter(|(_, hidden)| *hidden);
        hidden.map(|(row, _)| row).collect()
    }

    pub(super) fn guest_row(&mut self, row: u16, text: &Text) -> Vec<Action> {
        let row = match row {
            menu::POSSESS => Row::Places(self.id),
            menu::LEAVE => Row::Leave,
            menu::FREE => Row::Guests,
            _ => {
                let deed = self.guests.ui.toggle(&mut self.desktop, &self.texts);
                return self.guest_deed(deed, text);
            }
        };
        self.possess(row, text)
    }

    /// The places in which somebody wears something, or all of the seats of a machina.
    fn places(&self, actor: u32) -> Vec<u8> {
        let someone = match self.others.get(&actor) {
            _ if actor == self.id => &self.own,
            Some((_, someone)) => someone,
            None => return Vec::new(),
        };
        let Some(Body::Person(_, outfit)) = &someone.body else {
            return Vec::new();
        };
        if actor != self.id && machina(someone) {
            return vec![0, 1, 2];
        }
        let worn = |part: usize| outfit.pictures.get(part).is_some_and(|&p| p != 0);
        (0..4).filter(|&p| worn(PARTS[usize::from(p)])).collect()
    }

    /// Opens a menu, or does what one of its rows says.
    pub(super) fn possess(&mut self, row: Row, text: &Text) -> Vec<Action> {
        let ride = |yes| {
            if yes {
                "GAME_RIDE_PLACE"
            } else {
                "GAME_POSSESS_PLACE"
            }
        };
        let named = |name, places: Vec<u8>, row: &dyn Fn(u8) -> Row| -> Vec<(String, Row)> {
            let places = places.into_iter();
            places.map(|p| (format!("{name}_{p}"), row(p))).collect()
        };
        let rows = match row {
            Row::Lock => vec![
                ("GAME_POSSESS_TRANS_0".into(), Row::Places(self.id)),
                ("GAME_POSSESS_TRANS_1".into(), Row::Catalogue),
            ],
            Row::Unlock => {
                let leave = if self.possessed() {
                    Row::Guests
                } else {
                    Row::Leave
                };
                vec![
                    ("GAME_POSSESS_UNLOCK_0".into(), leave),
                    ("GAME_POSSESS_UNLOCK_1".into(), Row::Catalogue),
                ]
            }
            Row::Places(actor) => {
                let places = self.places(actor);
                if places.is_empty() {
                    self.notice(self.texts.get("GAME_RMENU_POSSESS_ERR_NOEQUIP").to_owned());
                }
                let other = self.others.get(&actor);
                let name = ride(other.is_some_and(|(_, other)| machina(other)));
                named(name, places, &|p| Row::Ask(actor, p))
            }
            Row::Guests if self.possessed() => {
                let filled =
                    |p: &u8| self.guests.taken[usize::from(*p)].is_some() || self.bag.sits(*p);
                let places = (0..4).filter(filled).collect();
                named(ride(machina(&self.own)), places, &Row::Free)
            }
            Row::Guests | Row::Leave => return vec![Action::Send(release(None))],
            Row::Free(place) if self.bag.sits(place) => {
                return vec![Action::Send(partner::release(place))];
            }
            Row::Free(place) => return vec![Action::Send(release(Some(place)))],
            Row::Ask(..) if !self.may_possess() => return Vec::new(),
            Row::Ask(actor, place) if actor == self.id => {
                let (desktop, texts) = (&mut self.desktop, &self.texts);
                self.guests.ui.write(place, desktop, texts, text);
                return Vec::new();
            }
            Row::Ask(actor, place) => {
                return possess(actor, place, "")
                    .map(Action::Send)
                    .into_iter()
                    .collect();
            }
            Row::Catalogue => {
                let deed = self.guests.ui.open(&mut self.desktop, &self.texts);
                return self.guest_deed(deed, text);
            }
            Row::Show(place) => {
                let deed = self.guests.ui.choose(place);
                return self.guest_deed(deed, text);
            }
        };
        let line = |(key, row): (String, Row)| {
            (self.texts.get(&key).to_owned(), BROWN, Choice::Possess(row))
        };
        let rows = rows.into_iter().map(line).collect();
        self.company.ui.open_menu(rows, &mut self.desktop, text);
        Vec::new()
    }

    pub(super) fn use_guests(&mut self, command: Command, text: &Text) -> Vec<Action> {
        let (desktop, hud) = (&mut self.desktop, &self.hud);
        let forbids = |word: &str| hud.forbids(word);
        let given = (&*self.texts, text);
        match self.guests.ui.command(command, desktop, given, forbids) {
            Ok(deed) => self.guest_deed(deed, text),
            Err(key) => {
                self.message = Some(self.texts.get(key).to_owned());
                Vec::new()
            }
        }
    }

    fn guest_deed(&mut self, deed: Option<guest_ui::Deed>, text: &Text) -> Vec<Action> {
        let packet = match deed {
            None => None,
            Some(guest_ui::Deed::Send(packet)) => Some(packet),
            Some(guest_ui::Deed::Possess(place, word)) => possess(self.id, place, &word),
            Some(guest_ui::Deed::Places) => {
                let rows = (0..4).map(|p| {
                    let name = self.texts.get(&format!("GAME_POSSESS_PLACE_{p}"));
                    (name.to_owned(), BROWN, Choice::Possess(Row::Show(p)))
                });
                let rows = rows.collect();
                self.company.ui.open_menu(rows, &mut self.desktop, text);
                let at = self.desktop.window(CATALOGUE).map(|w| w.at);
                if let Some(((x, y), popup)) = at.zip(self.desktop.window(POPUP)) {
                    popup.at = (x + 13, y + 46);
                }
                None
            }
        };
        packet.map(Action::Send).into_iter().collect()
    }

    /// The next frame of the windows and of the guide.
    pub(super) fn update_guests(&mut self, dt: f32, tables: &Tables, text: &Text) -> Vec<Action> {
        self.guests.prepares.1 += dt * 1000.0;
        self.hud.update(dt);
        self.menu.hide(self.no_rows(tables));
        let deed = self.guests.ui.update(dt, &mut self.desktop);
        self.guide();
        self.guest_deed(deed, text)
    }

    /// An effect at the guided item, as long as it is in sight, and one at the feet of the player that points there.
    fn guide(&mut self) {
        let Some(place) = &self.place else { return };
        let (about, effects) = (&self.guests.ui.about, &mut self.shows.effects);
        let there = about
            .as_ref()
            .and_then(|a| Some((a.ground, self.ground.at(a.ground)?)));
        let gone = |(id, _): &mut (u32, u32)| there.is_none_or(|(ground, _)| ground != *id);
        if let Some((_, handle)) = self.guests.marked.take_if(gone) {
            effects.stop(handle);
        }
        let endless = |number, at| Start {
            looped: Some(true),
            ..Start::at(number, at, GENERAL)
        };
        if let (Some((id, at)), None) = (there, self.guests.marked) {
            self.guests.marked = Some((id, effects.start(endless(GUIDED, at))));
        }
        let Some(about) = about else {
            self.guests
                .pointer
                .take()
                .into_iter()
                .for_each(|h| effects.stop(h));
            return;
        };
        let map = &place.land.map;
        let at = place.player.walker.position(map);
        let (x, z) = map.centre((about.cell.0.into(), about.cell.1.into()));
        // Its tip is on the other side than the face of a character (`0x8d3620`).
        let way = crate::select::facing(Vec3::new(x, at.y, z), at) as f32;
        let pointer = self.guests.pointer;
        let handle = pointer.unwrap_or_else(|| effects.start(endless(POINTER, at)));
        if let Some((place, yaw)) = effects.place(handle) {
            (*place, *yaw) = (at, way.to_radians());
        }
        self.guests.pointer = Some(handle);
    }

    /// Another map, on which nothing of all that is.
    pub(super) fn leave_guests(&mut self) {
        self.guests.ui.leave(&mut self.desktop);
        (self.guests.marked, self.guests.pointer) = (None, None);
    }

    /// How far the own character is with getting ready. Full if the server has not said how long it takes.
    pub(super) fn preparation(&self) -> Option<f32> {
        let (time, passed) = self.guests.prepares;
        let share = if time < 1 {
            1.0
        } else {
            (passed / time as f32).min(1.0)
        };
        (self.own.fight.words[1] & PREPARES != 0).then_some(share)
    }

    /// Fills the windows just before they are drawn, after that of the equipment.
    pub(super) fn prepare_guests(&mut self, tables: &Tables, painter: &Painter) {
        let (map, wearer) = (self.texts.map(self.map).to_owned(), self.wearer());
        let mut shelf = Shelf {
            bag: &self.bag,
            stock: &mut self.stock,
            tables,
            texts: &self.texts,
            loader: &self.loader,
            wearer,
        };
        self.guests
            .ui
            .prepare(&map, &mut self.desktop, &mut shelf, painter);
        let bow = self.weapon() == 10;
        let Some(window) = self.desktop.window(stock::EQUIPMENT) else {
            return;
        };
        // A machina has seats and no frames.
        if machina(&self.own) {
            return;
        }
        for (place, taken) in self.guests.taken.iter().enumerate() {
            let player = taken.is_some();
            if !player && !self.bag.sits(place as u8) {
                continue;
            }
            let slot = marked(place, bow).and_then(|at| {
                let slot = window.control(stock::SLOT + u16::from(at))?;
                Some((at, slot))
            });
            let Some((at, Look::Slot(slot))) = slot.map(|(at, c)| (at, &mut c.kind)) else {
                continue;
            };
            let nth = WORN.iter().position(|p| *p == at).unwrap_or(0);
            let (u, v) = ([144, 108, 72, 180][nth], [152, 116, 80, 188][nth]);
            let frame = match player {
                true => Sprite(Sheet::Chat, [u, 144, 36, 36]),
                false => Sprite(Sheet::Part53, [138, v, 36, 36]),
            };
            slot.frame = Some(frame);
            if !player {
                continue;
            }
            // A bow is worn on the left too.
            if let Some(item) = self.bag.worn(at) {
                let name = stock::name(item, tables, &self.texts);
                slot.tip = format!("{name} ({})", self.texts.get("GAME_POSSESS"));
                let word = &self.guests.words[place];
                if !word.is_empty() {
                    let lines = wrap(word, 256, &painter.text);
                    slot.tip = format!("{}\n{}", slot.tip, lines.join("\n"));
                }
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use eco_protocol::ground::Lying;
    use eco_protocol::possession::About;

    #[test]
    fn places_of_items() {
        let all = [0x39, 0x6B, 0x4F, 0x41, 0x66, 0x65, 0x54].map(place_of);
        let expected = [Some(2), Some(1), Some(3), Some(0), Some(1), Some(0), None];
        assert_eq!(all, expected);
        assert_eq!([0, 1, 2, 3].map(|p| marked(p, false)), WORN.map(Some));
        let bow = [Some(15), Some(15), Some(10), Some(11)];
        assert_eq!([0, 1, 2, 3].map(|p| marked(p, true)), bow);
    }

    #[test]
    fn guests_only_sort_their_bag() {
        let drop = |from, to: Option<u16>| {
            let to = to.map(|window| (window, None));
            harmless(&crate::ui::Drop { item: 1, from, to })
        };
        assert!(drop(stock::ITEMS, Some(stock::ITEMS)));
        assert!(drop(stock::ITEMS, Some(bar::WINDOW)));
        assert!(!drop(stock::ITEMS, None));
        assert!(!drop(stock::ITEMS, Some(stock::EQUIPMENT)));
        assert!(!drop(stock::EQUIPMENT, Some(stock::ITEMS)));
    }

    fn packet(text: &str) -> Vec<News> {
        let text: String = text.split(' ').collect();
        let byte = |i| u8::from_str_radix(&text[i..i + 2], 16).unwrap();
        let bytes: Vec<u8> = (0..text.len()).step_by(2).map(byte).collect();
        News::parse(u16::from_be_bytes([bytes[0], bytes[1]]), &bytes).unwrap()
    }

    pub const RANGES: Ranges = Ranges {
        objects: 1000.0,
        characters: 20,
        shadows: 10,
        shakes: false,
    };

    pub fn me() -> Me {
        Me {
            daily: false,
            special: true,
            actor: 1,
            person: 1,
            character: Character {
                map_id: 10_023_000,
                ..Default::default()
            },
            spot: Spot {
                cell: (128, 140),
                direction: 4,
            },
            speed: 410,
            outfit: Outfit {
                pictures: vec![0, 0, 0, 0, 0, 7],
                ..Default::default()
            },
            seat: None,
            range: 1,
            camp: Default::default(),
        }
    }

    /// The own character is number 1, on its map.
    pub fn playing(tables: &Tables, renderer: &Renderer) -> Field {
        let data = std::path::Path::new("../../data");
        let texts = Texts::open(data).unwrap();
        let mut field = Field::new(
            me(),
            Rc::new(texts),
            Rc::new(Lists::open(data).unwrap()),
            Rc::new(Rows::open(data).unwrap()),
            Loader::start(data.into()),
            tables,
            (1024, 768),
        );
        while field.place.is_none() {
            field.receive(tables, renderer, &mut Vec::new()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        field.state = State::Playing;
        field
    }

    #[test]
    fn the_own_modes_come_again_with_the_character() {
        let data = std::path::Path::new("../../data");
        let mut wardrobe = crate::character::Wardrobe::open(data).unwrap();
        let renderer = crate::viewer::tests::renderer(&mut wardrobe);
        let tables = Tables::open(data).unwrap();
        let mut field = playing(&tables, &renderer);
        field.own.camp.side = 2;
        let mut again = me();
        again.camp.modes = [0x42, 1];
        field.news(News::Me(Box::new(again)), &tables);
        let camp = field.own.camp;
        assert_eq!((camp.modes, camp.side), ([0x42, 1], 2));
    }

    /// Player 1 is the own one; 2 and 3 are others.
    #[test]
    fn who_sits_where_and_may_do_what() {
        let data = std::path::Path::new("../../data");
        let mut wardrobe = crate::character::Wardrobe::open(data).unwrap();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let (_, renderer) = crate::viewer::gpu(&instance, None, &mut wardrobe).unwrap();
        let tables = Tables::open(data).unwrap();
        let text = Text::open(crate::text::LINE).unwrap();
        let mut field = playing(&tables, &renderer);
        let mut actions = Vec::new();
        let hear = |field: &mut Field, line: &str| {
            packet(line).into_iter().for_each(|news| {
                field.news(news, &tables);
            });
            let (actions, _) = field.update(0.03, &tables, RANGES, &text);
            let sent = actions.into_iter().filter_map(|a| match a {
                Action::Send(packet) => Some(packet),
                _ => None,
            });
            sent.collect::<Vec<_>>()
        };
        let cell = |field: &Field, id| field.others[&id].0.cell();
        let unseen = |field: &Field, id| field.others[&id].1.unseen;

        // 2 comes before its host 3, and is where that one is as soon as it is there.
        hear(
            &mut field,
            "120C 00000002 64 64 019A 04 00000003 02 0000000000000000",
        );
        assert!(unseen(&field, 2) && cell(&field, 2) == (100, 100));
        hear(
            &mut field,
            "120C 00000003 82 8C 019A 04 FFFFFFFF 00 0000000000000000",
        );
        assert!(!unseen(&field, 3) && cell(&field, 2) == (130, 140));
        // The host is gone, and the guest is free all the same.
        hear(&mut field, "1780 00000002 00000000 02 81 8B 02");
        assert!(!unseen(&field, 2) && cell(&field, 2) == (129, 139));

        // 2 comes to the own character, then goes over to 3.
        hear(&mut field, "177B 00000002 00000001 03");
        assert_eq!(field.guests.taken, [None, None, None, Some(2)]);
        assert_eq!(cell(&field, 2), (128, 140));
        assert_eq!(field.no_rows(&tables)[..2], [menu::POSSESS, menu::LEAVE]);
        // Without a ring, a shop job and a master there are no rows about them.
        let hidden = field.no_rows(&tables);
        for row in [menu::OWN_SHOP, menu::RING, menu::MASTER] {
            assert!(hidden.contains(&row));
        }
        field.me.job = 0x71;
        assert!(!field.no_rows(&tables).contains(&menu::OWN_SHOP));
        // The pieces of a dungeon count as its map.
        let map = std::mem::replace(&mut field.map, 60_002_001);
        let picture = field.hud.dungeon.replace(Default::default());
        assert!(!field.no_rows(&tables).contains(&menu::WORLD_MAP));
        (field.map, field.hud.dungeon) = (map, picture);
        assert_eq!(
            field.not_as_guest(NOT_POSSESSED),
            Some("GAME_SMSG_SKILL_USEERR49")
        );
        field.guests.words[3] = "Hi".into();
        hear(&mut field, "177B 00000002 00000003 00");
        assert!(!field.possessed());
        hear(&mut field, "1780 FFFFFFFF 00000001 03 00 00 00");
        assert!(field.guests.words[3].is_empty());

        // A refusal changes nothing.
        hear(&mut field, "177B 00000001 FFFFFFFF EB");
        assert!(field.own.seat.is_none() && !field.bound());
        assert_eq!(field.places(1), [3]);
        assert!(field.may_possess());
        let asked = field.possess(Row::Ask(3, 2), &text);
        assert!(
            matches!(&asked[..], [Action::Send(p)] if p[..] == [0x17, 0x7A, 0, 0, 0, 3, 2, 1, 0])
        );

        // In 3: it is carried, does not walk or tell of steps, and only some skills are not for it.
        hear(&mut field, "177B 00000001 00000003 01");
        let own = |field: &Field| field.place.as_ref().unwrap().player.walker.cell();
        assert!(own(&field) == (130, 140) && field.own.unseen);
        assert!(!field.own.personal());
        assert!(field.bound() && !field.waits() && !field.may_possess());
        assert_eq!(
            field.not_as_guest(NOT_INSIDE),
            Some("GAME_SMSG_SKILL_USEERR25")
        );
        assert_eq!(field.not_as_guest(NOT_POSSESSED), None);
        assert_eq!(field.no_rows(&tables)[..2], [menu::POSSESS, menu::FREE]);
        assert!(field.stance(3).host && field.stance(1).rows.len() == 1);
        let there = Vec2::new(0.0, 0.0);
        field.place.as_mut().unwrap().player.go(there);
        for _ in 0..40 {
            assert!(hear(&mut field, "1784 00000000").is_empty());
        }
        assert_eq!(own(&field), (130, 140));
        let holds = 1_000_000_005;
        let lying = Lying {
            id: holds,
            kind: 60_156_401,
            cell: (130, 140),
            count: 1,
            source: 0,
            waits: false,
            comment: "Take me".into(),
            flags: 1,
            fused: false,
        };
        field.news(News::Ground(Lies::Appear(Box::new(lying))), &tables);
        assert!(field.take(holds, &tables).is_empty() && field.talk(3).is_empty());
        let left = field.possess(Row::Leave, &text);
        assert!(matches!(&left[..], [Action::Send(p)] if p[..] == [0x17, 0x7F, 0xFF]));
        // The host leaves the game: it waits in its own item, seen by nobody else.
        hear(&mut field, "177B 00000001 00000001 01");
        assert!(field.waits() && !field.own.unseen);
        hear(&mut field, "1780 00000001 FFFFFFFF 01 80 8C 04");
        assert!(field.own.seat.is_none() && own(&field) == (128, 140));
        assert!(field.own.personal());
        // What was written at an item is kept with it, and the guide to it ends.
        assert_eq!(field.take(holds, &tables), [item::pick_up(holds)]);
        assert_eq!(field.guests.words[3], "Take me");
        field.guests.ui.about = Some(About {
            ground: holds,
            item: 60_156_401,
            level: 1,
            most: [0; 3],
            values: [0; 14],
            cell: (130, 140),
        });
        hear(&mut field, "07DF 3B9ACA05");
        assert!(field.guests.ui.about.is_none());
        // A guest that is gone without a word leaves its place.
        hear(&mut field, "177B 00000002 00000001 03");
        assert!(field.possessed());
        hear(&mut field, "1211 00000002");
        assert!(!field.possessed());

        // A partner in the armor counts like a player, and is let go in its own way.
        field.take_place(3, 9, Some([0; 3]));
        assert_eq!(field.no_rows(&tables)[..2], [menu::POSSESS, menu::LEAVE]);
        let key = "GAME_RMENU_POSSESS_REMOVE";
        let rows = field.stance(1).rows;
        assert_eq!(rows.iter().filter(|r| r.0 == key).count(), 1);
        let free = field.possess(Row::Free(3), &text);
        assert!(matches!(&free[..], [Action::Send(p)] if p[..] == [0x17, 0xA4, 3]));
        field.take_place(3, 0, None);
        assert!(!field.possessed());

        // The pet of a guest is out of sight with it, and half there with one that waits.
        hear(
            &mut field,
            "122F 00000004 17 00000001 00000000000000000000 80 8C 019A 04 0000000000000005 0000000000000005",
        );
        assert_eq!(field.pets.owner(4), Some(1));
        hear(&mut field, "177B 00000001 00000003 02");
        assert!(unseen(&field, 4) && field.others[&4].1.apart());
        hear(&mut field, "177B 00000001 00000001 02");
        assert!(!unseen(&field, 4) && field.others[&4].1.veiled);

        // The sleigh has a seat for whoever is in the necklace of its rider, and none for the right hand.
        let mut outfit = Outfit::default();
        outfit.mount.item = 10_057_850;
        let host = &mut field.others.get_mut(&3).unwrap().1;
        host.body = Some(Body::Person(Box::default(), outfit));
        host.ride(&tables, &mut field.loader);
        let rides = |field: &Field| field.others[&3].1.mount.as_ref().unwrap().waiting();
        while rides(&field) {
            field.receive(&tables, &renderer, &mut actions).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        hear(&mut field, "177B 00000001 00000003 02");
        assert!(field.own.perch.is_some() && !field.own.unseen);
        assert!(!unseen(&field, 4));
        hear(&mut field, "177B 00000001 00000003 00");
        assert!(field.own.perch.is_none() && field.own.unseen);
    }
}
