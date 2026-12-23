//! The part of the map screen that is about flying gardens: going on board, what is built there, furniture, and flights.
//!
//! From eco.exe: going on board `0x851850` and `0x883970`, a part `0x84fa40`, furniture `0x8d5a90`, `0x850130` and `0x850240`, its menu
//! `0x9164b0` and `0x91d590`, sitting `0x9047d0` and `0x8fd8e0`, places with events `0x8a27c0`.

use super::*;
use crate::actor::ride::Perch;
use crate::airship::{HOISTED, Parts, Ship, Side as Where};
use crate::effect::MOTION;
use crate::flight::{Flight, TARGET, Turn};
use crate::furniture::{bone, saddles};
use crate::garden_ui::Windows;
use crate::placing::{self, GHOST, Hand, Placing, What};
use eco_protocol::garden::{self as wire, Garden as Told, Object, Piece};
use glam::Quat;
use std::collections::HashMap;

/// The menus of a piece, and of its seats.
pub const MENU: u16 = 0x544;
pub const SEATS: u16 = 0x545;
/// Rows of the menu, with the numbers of the client.
const TAKE_AWAY: u32 = 0x91;
const REARRANGE: u32 = 0x93;
const USE: u32 = 0x92;
const BLOCK: u32 = 0x94;
const PASS: u32 = 0x95;
const RIDE: u32 = 0x9D;
const GET_OFF: u32 = 0x9E;

/// Motion, effect and time of one who climbs the rope.
const BOARDS: u16 = 10;
const CLIMBS: u32 = 8014;
const BOARDS_SECONDS: f32 = 5.0;
const STANDS: u16 = 111;
const ROPE: &str = "fg_rope_01";

#[derive(Default)]
pub struct Garden {
    pub ship: Ship,
    /// It is the player's own.
    pub own: bool,
    /// The map that is being entered, what is built there, and whose it is.
    coming: Option<(u32, Parts, bool)>,
    flight: Option<Flight>,
    /// For how long the player has been climbing the rope.
    climbs: Option<f32>,
    pub pieces: BTreeMap<u32, Piece>,
    /// What starts an event, on any map.
    objects: BTreeMap<u32, Object>,
    /// What the player has said about walking through one.
    passes: HashMap<u32, bool>,
    /// On which piece somebody sits, and where on it.
    sitting: HashMap<u32, (u32, usize)>,
    /// The piece whose menu is open.
    chosen: u32,
    placing: Option<Placing>,
    pub windows: Windows,
}

impl Garden {
    pub fn flies(&self) -> bool {
        self.flight.is_some()
    }

    /// Another map.
    pub fn leave(&mut self) {
        *self = Self {
            coming: self.coming.take(),
            ..Self::default()
        };
    }

    /// Which event a click on somebody starts, and from how many cells away (`0x9129d0`).
    pub fn event_of(&self, id: u32, range: i32) -> (u32, i32) {
        match self.objects.get(&id) {
            Some(object) if object.model == ROPE => (object.event, 0),
            Some(object) => (object.event, 3),
            None => (id, range),
        }
    }

    pub fn starts_event(&self, id: u32) -> bool {
        self.objects.contains_key(&id)
    }

    fn passable(&self, id: u32, tables: &Tables) -> bool {
        let known = || {
            let piece = self.pieces.get(&id)?;
            Some(tables.more.furniture.get(&piece.item)?.passable)
        };
        self.passes
            .get(&id)
            .copied()
            .or_else(known)
            .unwrap_or(false)
    }

    /// The storage took something or gave it out, or not. Lumeris answers with the packets of the warehouse.
    pub fn answer(
        &mut self,
        result: i32,
        desktop: &mut Desktop,
        texts: &Texts,
    ) -> Vec<stock::Deed> {
        let Some((key, over)) = self.windows.moved(result) else {
            return Vec::new();
        };
        let close = over.then(|| self.windows.close_store(desktop)).flatten();
        let line = stock::Deed::Line(texts.get(&key).to_owned());
        [line].into_iter().chain(close).collect()
    }

    pub fn carry(
        &mut self,
        into: bool,
        id: u32,
        n: u16,
        (bag, texts): (&Bag, &Texts),
        tables: &Tables,
    ) -> Option<stock::Deed> {
        let item = match into {
            true => bag.get(id),
            false => self.windows.item(id),
        };
        let item = item?.clone();
        let onto = self.windows.stacks(&item, tables);
        self.windows.carry(into, &item, n, onto, (bag, texts))
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, painter: &Painter) {
        self.windows.prepare(&self.pieces, desktop, shelf, painter);
        if let Some(placing) = &mut self.placing {
            placing.prepare(desktop, shelf.texts, &painter.text);
        }
    }
}

/// Around X, then Y, then Z (`0x8f2a90`).
pub fn turned_by(degrees: [i16; 3]) -> Quat {
    let [x, y, z] = degrees.map(|d| f32::from(d).to_radians());
    Quat::from_rotation_z(z) * Quat::from_rotation_y(y) * Quat::from_rotation_x(x)
}

impl Field {
    pub(super) fn hear_garden(&mut self, told: Told, tables: &Tables) -> Vec<Action> {
        let effects = &mut self.shows.effects;
        match told {
            Told::Enter {
                map,
                spot,
                parts,
                own,
            } => {
                self.garden.coming = Some((map, parts, own));
                let ground = self.map / 10_000_000 == 1;
                let actions = self.happen(News::ChangeMap { map, spot }, tables);
                // From the ground one climbs the rope.
                if ground && matches!(self.state, State::Going(..)) {
                    let here = Start::at(CLIMBS, self.position(), GENERAL);
                    self.shows.effects.start(here);
                    let loader = &mut self.loader;
                    self.own.perform(BOARDS, true, 10, false, tables, loader);
                    self.fade.cover_in(BOARDS_SECONDS);
                    self.garden.climbs = Some(0.0);
                }
                return actions;
            }
            Told::Flight { map, spot } => {
                let actions = self.happen(News::ChangeMap { map, spot }, tables);
                if Where::of(self.map) == Some(Where::Deck) {
                    self.garden.flight = Some(Flight::new());
                    self.garden.ship.fly();
                    self.desktop.shelve(true);
                }
                return actions;
            }
            Told::Object(object) => self.put_object(object, tables),
            Told::Pieces(pieces) => {
                for piece in pieces {
                    self.set_up(piece, tables);
                }
            }
            Told::Gone(id) => {
                let sitting = self.garden.sitting.iter();
                let on_it = sitting.filter(|(_, (piece, _))| *piece == id);
                for who in on_it.map(|(who, _)| *who).collect::<Vec<_>>() {
                    self.sit_down(who, id, -1, tables);
                }
                self.garden.pieces.remove(&id);
                self.garden.passes.remove(&id);
                self.garden.objects.remove(&id);
                self.others.remove(&id);
                self.shows.vanish(id);
            }
            Told::Does {
                actor: id,
                motion: number,
                then,
                effect,
            } => {
                let known = self.garden.pieces.contains_key(&id);
                let Some((_, actor)) = self.others.get_mut(&id).filter(|_| known) else {
                    return Vec::new();
                };
                effects.stop_of(id, MOTION);
                if let Ok(effect @ 1..) = u32::try_from(effect) {
                    effects.start(Start::on(effect, id, MOTION));
                }
                let then = if then == 0 { STANDS } else { then };
                actor.idle = Some(motion(then));
                let repeat = number == then;
                actor.perform(number, repeat, 10, false, tables, &mut self.loader);
            }
            Told::Moved { actor, at, turn } => {
                if let Some(piece) = self.garden.pieces.get_mut(&actor)
                    && let Some((walker, someone)) = self.others.get_mut(&actor)
                    && let Some(place) = &self.place
                {
                    (piece.at, piece.turn) = (at, turn);
                    walker.fix(
                        &place.land.map,
                        Vec3::from(at.map(f32::from)),
                        turned_by(turn),
                    );
                    someone.appear();
                }
            }
            Told::Stays(code) => {
                let key = format!("GAME_FCASTLE_DELETEFURNITURE_ERR_{}", -i64::from(code));
                self.notice(self.texts.get(&key).to_owned());
            }
            Told::Sit {
                result: 0,
                piece,
                seat,
            } => self.sit_down(self.id, piece, seat, tables),
            Told::Sit { result, .. } => {
                let key = format!("GAME_RMENU_FURNITURE_RIDE_ERR{result}");
                self.notice(self.texts.get(&key).to_owned());
            }
            Told::Sits {
                person,
                piece,
                seat,
            } => {
                let mut others = self.others.iter();
                let who = others.find(|(_, (_, a))| a.kind == Kind::Player && a.person == person);
                if let Some(id) = who.map(|(id, _)| *id) {
                    self.sit_down(id, piece, seat, tables);
                }
            }
            Told::Area {
                event,
                from,
                to,
                effect,
            } => self.set_events(event, from, to, effect),
            Told::Store(limit) => {
                let title = self.texts.get("GAME_FLYGARDEN_WAREHOUSE_WND");
                self.garden
                    .windows
                    .open_store(limit, &mut self.desktop, title);
            }
            Told::Stored(item) => self.garden.windows.stored(*item),
            Told::AllStored => {}
            Told::Carried(result) => {
                let deeds = self.garden.answer(result, &mut self.desktop, &self.texts);
                return self.manage(deeds, tables);
            }
            Told::Craft(bits) => {
                let title = self.texts.get("GAME_FLYGARDEN_MAKE_WND");
                self.garden
                    .windows
                    .show_parts(bits, &mut self.desktop, title);
            }
        }
        Vec::new()
    }

    /// One of the windows of a garden.
    pub(super) fn use_garden(&mut self, used: Command, tables: &Tables) -> Option<Vec<Action>> {
        let desktop = &mut self.desktop;
        if used.0 == placing::WINDOW {
            let done = self.garden.placing.as_mut()?.command(used.1, desktop);
            let packets = match done {
                Some(true) => self.put_down(tables),
                Some(false) => {
                    self.stop_placing();
                    Vec::new()
                }
                None => Vec::new(),
            };
            return Some(packets.into_iter().map(Action::Send).collect());
        }
        if !garden_ui::WINDOWS.contains(&used.0) {
            return None;
        }
        let title = self.texts.get("GAME_FURNITURELIST_TITLE");
        let deed = self.garden.windows.command(used, desktop, title);
        Some(self.manage(deed, tables))
    }

    /// Two clicks on a piece of furniture in the bag (`0x91f8e0`).
    pub(super) fn place_from_bag(&mut self, busy: bool, tables: &Tables) -> Option<stock::Deed> {
        let side = Where::of(self.map);
        let furniture = |id: u32| {
            let item = self.bag.get(id)?;
            let class = tables.items.get(&item.kind)?.class;
            // Partners and mounts that can stand somewhere too, for visitors as well.
            let known = side.is_some() && tables.more.furniture.contains_key(&item.kind);
            let own = match class {
                0x14 => self.garden.own,
                // The buildings of castles are used like other items on the own garden, and nowhere else.
                0x25 if side.is_none() || !self.garden.own => false,
                0x54..=0x58 if known => true,
                _ => return None,
            };
            Some((item.kind, own))
        };
        let (_, id) = self.desktop.twice.filter(|t| t.0 == stock::ITEMS)?;
        let (item, may) = furniture(id)?;
        self.desktop.twice = None;
        if busy || self.garden.placing.is_some() {
            return None;
        }
        if !may || side.is_none() {
            let line = self.texts.get("GAME_SMSG_ITEM_USEERR21");
            return Some(stock::Deed::Line(line.to_owned()));
        }
        let place = (self.position(), [0; 3], 0.0);
        self.start_placing(What::Item(id), item, place, tables);
        let place = self.place.as_mut()?;
        place.player.stop(&place.land.map).map(stock::Deed::Send)
    }

    /// The piece that follows the mouse is one of the others, with a number that nobody has.
    fn start_placing(
        &mut self,
        what: What,
        item: u32,
        place: (Vec3, [i16; 3], f32),
        tables: &Tables,
    ) {
        let Some(row) = tables.more.furniture.get(&item) else {
            return;
        };
        let (Some(map), placing) = (
            self.place.as_ref().map(|p| &p.land.map),
            Placing::new(what, item, row.leans, place),
        ) else {
            return;
        };
        let spot = Spot {
            cell: (0, 0),
            direction: 0,
        };
        let mut walker = Walker::new(map, spot);
        walker.fix(map, placing.at, turned_by(placing.turn()));
        let mut ghost = Actor::new(Kind::Furniture).solid(0.7);
        (ghost.scale, ghost.idle) = (row.scale, Some(motion(STANDS)));
        ghost.dress(Body::Creature(row.pict), tables, &mut self.loader);
        self.others.insert(GHOST, (walker, ghost));
        placing.open(&mut self.desktop, &self.texts);
        self.garden.placing = Some(placing);
    }

    /// Gives whether there was one.
    pub(super) fn stop_placing(&mut self) -> bool {
        let Some(placing) = self.garden.placing.take() else {
            return false;
        };
        self.others.remove(&GHOST);
        self.desktop.close(placing::WINDOW);
        if let What::Piece(id) = placing.what
            && let Some((_, piece)) = self.others.get_mut(&id)
        {
            piece.fight.fades = false;
        }
        true
    }

    /// Before the player walks: the piece goes where the mouse holds it, on top of what is there.
    fn lead_ghost(&mut self, tables: &Tables) {
        let Some(placing) = &mut self.garden.placing else {
            return;
        };
        placing.read(&mut self.desktop);
        let cursor = self.desktop.cursor;
        let (control, shift) = (self.keys.control, self.keys.shift);
        let mut there = false;
        match &mut placing.hand {
            Some(Hand::Moves(at, moved)) if *at != cursor => {
                (*at, *moved, there) = (cursor, true, true);
            }
            Some(Hand::Turns(at, moved)) if *at != cursor => {
                let by = at.0 - cursor.0;
                (*at, *moved) = (cursor, true);
                placing.turn_by(by, control, shift);
            }
            _ => {}
        }
        let there = there.then(|| self.ground_under_mouse()).flatten();
        let (Some(place), Some(placing)) = (&self.place, &mut self.garden.placing) else {
            return;
        };
        if let Some(there) = there {
            placing.move_to(there);
        }
        let map = &place.land.map;
        placing.at.y = map.ground(placing.at.x, placing.at.z) + placing.height();
        let (at, turned) = (placing.at, turned_by(placing.turn()));
        let carries = |item: u32| tables.more.furniture.get(&item).map_or(0, |r| r.carries);
        let solids = |id: u32| {
            let (walker, actor) = self.others.get(&id)?;
            Some(actor.solids(walker.position(map), walker.rotation()))
        };
        let rest = self.garden.pieces.iter();
        let rest = rest.filter(|(id, _)| placing.what != What::Piece(**id));
        let rest: Vec<_> = rest
            .filter_map(|(id, piece)| Some((solids(*id)?, carries(piece.item))))
            .collect();
        let own = self.others.get(&GHOST).map(|(_, a)| a.solids(at, turned));
        let own = own.unwrap_or_default();
        let stands = placing::rest(&own, at, carries(placing.item), &rest);
        placing.at.y = stands.unwrap_or(at.y);
        placing.stands = stands.is_some();
        if let Some((walker, _)) = self.others.get_mut(&GHOST) {
            walker.fix(map, placing.at, turned);
        }
    }

    /// Where the mouse is on the ground.
    fn ground_under_mouse(&self) -> Option<Vec3> {
        let place = self.place.as_ref()?;
        let (eye, [way, ..]) = (self.camera.eye(), self.rays());
        let cell = place.player.walker.cell();
        crate::walk::pick(&place.land.map, cell, eye, way).map(|(_, at)| at)
    }

    /// The real piece, which only fades away, does not get in the way.
    pub(super) fn on_ghost(&self) -> bool {
        let place = self.place.as_ref().zip(self.others.get(&GHOST));
        place.is_some_and(|(place, (walker, ghost))| {
            let (at, turned) = (walker.position(&place.land.map), walker.rotation());
            let (eye, rays) = (self.camera.eye(), self.rays());
            rays.iter().any(|&way| ghost.hit(at, turned, eye, way))
        })
    }

    /// The left button on the piece that is put down: held it moves that, a click leaves it there. Gives whether the button
    /// was for it.
    /// TODO: the original moves the mouse to the foot of the piece first; do so once the window can move the mouse.
    pub(super) fn hold_piece(&mut self, tables: &Tables, packets: &mut Vec<Vec<u8>>) -> bool {
        if self.garden.placing.is_none() {
            return false;
        }
        let taken = self.mouse.pressed.is_some() && self.desktop.idle();
        let on_it = taken && self.on_ghost();
        let cursor = self.desktop.cursor;
        let Some(placing) = &mut self.garden.placing else {
            return false;
        };
        if on_it {
            self.mouse.pressed = None;
            placing.hand = Some(Hand::Moves(cursor, false));
        }
        let Some(Hand::Moves(_, moved)) = placing.hand else {
            return false;
        };
        if std::mem::take(&mut self.mouse.released) {
            placing.hand = None;
            if !moved {
                packets.extend(self.put_down(tables));
            }
        }
        true
    }

    /// The right button turns it, and a click with that ends it all. Gives whether the button was for it.
    pub(super) fn turn_piece(&mut self, down: bool) -> bool {
        let free = !self.desktop.covered();
        let cursor = self.desktop.cursor;
        let Some(placing) = &mut self.garden.placing else {
            return false;
        };
        match (down, placing.hand) {
            (true, None) if free => placing.hand = Some(Hand::Turns(cursor, false)),
            (false, Some(Hand::Turns(_, moved))) => {
                placing.hand = None;
                if !moved {
                    self.stop_placing();
                }
            }
            _ => return false,
        }
        true
    }

    /// `0x9190a0`
    fn put_down(&mut self, tables: &Tables) -> Vec<Vec<u8>> {
        self.lead_ghost(tables);
        let (Some(place), Some(placing), Some(side)) =
            (&mut self.place, &self.garden.placing, Where::of(self.map))
        else {
            return Vec::new();
        };
        let map = &place.land.map;
        let (at, turn) = (placing.at, placing.turn());
        let own = self.others.get(&GHOST);
        let own = own.map(|(_, a)| a.solids(at, turned_by(turn)));
        let walls = self.garden.ship.walls();
        let own = own.unwrap_or_default();
        let inside = own
            .iter()
            .all(|b| placing::inside(b, side, map.width, &walls));
        if !(inside && placing.stands && map.stand(map.cell_at(at.x, at.z), false)) {
            let line = self.texts.get("GAME_FURNITURE_SET_FAIL").to_owned();
            self.message = Some(line.clone());
            self.notice(line);
            return Vec::new();
        }
        let spot = [at.x, at.y, at.z].map(|v| v as i16);
        let packet = match placing.what {
            What::Item(id) => wire::put_down(id, spot, turn, false),
            What::Piece(id) => wire::put_down(id, spot, turn, true),
        };
        let looks = place.player.turn_to(at, map);
        self.stop_placing();
        looks.into_iter().chain([packet]).collect()
    }

    /// A part was put on or taken off, for everybody on board.
    pub(super) fn build(
        &mut self,
        item: u32,
        place: u32,
        color: u8,
        tables: &Tables,
    ) -> Vec<Action> {
        self.things.boards.build(item, place);
        let ship = &mut self.garden.ship;
        let (Some(part), Some(side)) = (ship.parts.get_mut(place as usize), Where::of(self.map))
        else {
            return Vec::new();
        };
        *part = (item, color);
        // Those of the other side are built when one goes there.
        if (place < 6) == (side == Where::Deck) {
            ship.ordered = Some(self.loader.ship(ship.parts, side));
        }
        let hoists = side == Where::Deck && ship.hoists(place, tables);
        hoists
            .then_some(Action::Sound(HOISTED))
            .into_iter()
            .collect()
    }

    /// The map is there.
    pub(super) fn arrive_on_board(&mut self) {
        self.garden.climbs = None;
        let coming = self.garden.coming.take();
        let coming = coming.filter(|(map, ..)| *map == self.map);
        let Some(side) = Where::of(self.map) else {
            self.desktop.close(garden_ui::ICON);
            return;
        };
        // A map of a garden without 0x1BE4 has the parts that every garden begins with.
        let (_, parts, own) = coming.unwrap_or_default();
        (self.garden.own, self.things.boards.own) = (own, own);
        self.camera.board(side == Where::Deck);
        self.garden.ship.parts = parts;
        self.garden.ship.ordered = Some(self.loader.ship(parts, side));
        for (place, (item, _)) in (0..).zip(parts) {
            self.things.boards.build(item, place);
        }
        garden_ui::show_icon(&mut self.desktop);
    }

    /// The list of kinds of objects has nothing to add for the ones that the server sends (`base.otl`): one cell where one can
    /// still walk, and no offset.
    fn put_object(&mut self, object: Object, tables: &Tables) {
        let Some(place) = &self.place else { return };
        let walker = Walker::new(&place.land.map, object.spot);
        let mut actor = Actor::new(Kind::Npc);
        actor.idle = Some(motion(STANDS));
        let body = Body::Thing(object.model.clone());
        actor.dress(body, tables, &mut self.loader);
        self.others.insert(object.actor, (walker, actor));
        self.garden.objects.insert(object.actor, object);
    }

    /// The text above each (`0x8ac820`). Ropes of others are not there if the settings say so (`0x8ad7e0`).
    pub(super) fn draw_objects(&mut self, painter: &mut Painter, options: &Options) {
        let own_only = options.named("GardenRopeDisp") != 0;
        let no_ropes = self.things.range(0x80, 0) < 0;
        let signs = options.named("ObjSignBoardComment");
        let lit = self.under_mouse();
        for (id, object) in &self.garden.objects {
            let Some(at) = self.others.get_mut(id).zip(self.place.as_ref()) else {
                continue;
            };
            let ((walker, actor), place) = at;
            let own = object.person == self.company.circle.me;
            actor.fight.fades = object.model == ROPE && (no_ropes || own_only && !own);
            let shown = signs == 0 || signs == 1 && lit == Some(*id);
            if actor.fight.fades || !shown || object.title.is_empty() {
                continue;
            }
            let feet = walker.position(&place.land.map);
            if let Some(at) = self.project(feet + Vec3::Y * 100.0) {
                let at = (at.x as i32, at.y as i32);
                balloon::draw_title(painter, at, &object.title, 0xFFFF_FFFF);
            }
        }
    }

    fn set_up(&mut self, piece: Piece, tables: &Tables) {
        let Some(place) = &self.place else { return };
        let mut row = tables.more.furniture.get(&piece.item);
        // Some show a doll of a monster.
        let doll = tables.monsters.get(&piece.pict);
        let doll = doll.filter(|_| piece.pict > 0 && row.is_none_or(|row| row.kind == 0));
        let look = doll.map(|m| (m.pict, m.scale, m.set));
        let Some((pict, scale, set)) = look.or(row.map(|r| (r.pict, r.scale, 0))) else {
            return;
        };
        let mut turn = piece.turn;
        if row.take_if(|row| !row.leans).is_some() {
            (turn[0], turn[2]) = (0, 0);
        }
        let map = &place.land.map;
        let spot = Spot {
            cell: (0, 0),
            direction: 0,
        };
        let mut walker = Walker::new(map, spot);
        walker.fix(map, Vec3::from(piece.at.map(f32::from)), turned_by(turn));
        let mut actor = Actor::new(Kind::Furniture);
        actor.name.clone_from(&piece.name);
        (actor.scale, actor.set) = (scale, set);
        actor.shadow = tables
            .more
            .furniture
            .get(&piece.item)
            .is_some_and(|r| r.shadow);
        let number = if piece.motion == 0 {
            STANDS
        } else {
            piece.motion
        };
        actor.idle = Some(motion(number));
        actor.dress(Body::Creature(pict), tables, &mut self.loader);
        let id = piece.actor;
        self.others.insert(id, (walker, actor));
        self.garden.pieces.insert(id, piece);
    }

    /// The motion comes from the table, for the piece and the seat. No `seat`: gets up.
    fn sit_down(&mut self, who: u32, piece: u32, seat: i32, tables: &Tables) {
        // None as the motion: a saddle has a whole set of them, see [`Self::seat_people`].
        let there = || {
            let seat = usize::try_from(seat).ok()?;
            let item = self.garden.pieces.get(&piece)?.item;
            let number = match saddles(item, tables) {
                Some(sets) => sets.get(seat).map(|_| None),
                None => Some(Some(tables.more.furniture.get(&item)?.seats.get(seat)?.0)),
            };
            Some((seat, number?))
        };
        let there = there();
        let sitting = &mut self.garden.sitting;
        let number = match there {
            Some((seat, number)) => {
                sitting.insert(who, (piece, seat));
                number
            }
            None if sitting.remove(&who).is_none() => return,
            None => Some(STANDS),
        };
        let actor = match self.others.get_mut(&who) {
            _ if who == self.id => &mut self.own,
            Some((_, actor)) => actor,
            None => return,
        };
        match number {
            Some(number) => {
                actor.perform(number, true, 10, false, tables, &mut self.loader);
            }
            None => actor.relax(),
        }
    }

    /// Whoever sits is where the seat is now. After [`Self::carry`], which takes everybody off.
    pub(super) fn seat_people(&mut self, tables: &Tables) -> Option<Action> {
        // Whoever walks gets up. The client was not seen to do that, but nothing keeps one from walking there either.
        let walks = |walker: &Walker| walker.gait.is_some();
        let player = &self.place.as_ref()?.player.walker;
        let gets_up = self
            .garden
            .sitting
            .get(&self.id)
            .copied()
            .filter(|_| walks(player));
        let (others, pieces) = (&self.others, &self.garden.pieces);
        let stays = |who: &u32| *who == self.id || others.get(who).is_some_and(|(w, _)| !walks(w));
        let (me, up) = (self.id, gets_up.is_some());
        (self.garden.sitting).retain(|who, (piece, _)| {
            pieces.contains_key(piece) && stays(who) && !(up && *who == me)
        });
        let map = &self.place.as_ref()?.land.map;
        let seat = |&(piece, seat): &(u32, usize)| {
            let (walker, actor) = self.others.get(&piece)?;
            let bone = actor.bone(
                walker.position(map),
                walker.rotation(),
                bone(seat).as_bytes(),
            )?;
            let sets = saddles(pieces.get(&piece)?.item, tables);
            let set = sets.and_then(|sets| sets.get(seat).copied());
            Some(Perch::at(bone, set.unwrap_or(0)))
        };
        let seats = self.garden.sitting.iter();
        let seats: Vec<_> = seats
            .filter_map(|(who, at)| Some((*who, seat(at)?)))
            .collect();
        for (who, seat) in seats {
            let actor = match self.others.get_mut(&who) {
                _ if who == self.id => &mut self.own,
                Some((_, actor)) => actor,
                None => continue,
            };
            actor.sit_on(Some(seat), tables, &mut self.loader);
        }
        gets_up.map(|(piece, _)| Action::Send(wire::sit(piece, None)))
    }

    /// Before the player walks: what is in the way on a garden, where cells do not count.
    pub(super) fn fence(&mut self, tables: &Tables) {
        self.lead_ghost(tables);
        let garden = &self.garden;
        let Some(place) = self.place.as_mut() else {
            return;
        };
        if Where::of(self.map).is_none() {
            place.player.solids = None;
            return;
        }
        let map = &place.land.map;
        // Not the one that is carried around either.
        let held = garden.placing.as_ref().map(|placing| placing.what);
        let blocks = |id: u32| !garden.passable(id, tables) && held != Some(What::Piece(id));
        let ids = garden.pieces.keys().filter(|id| blocks(**id));
        let pieces = ids.filter_map(|id| self.others.get(id));
        let furniture = pieces.flat_map(|(w, a)| a.solids(w.position(map), w.rotation()));
        place.player.solids = Some(furniture.chain(garden.ship.solids()).collect());
    }

    /// 0x0C80: the cells from one to another start this event, or none.
    fn set_events(&mut self, event: u32, from: (u32, u32), to: (u32, u32), effect: u32) {
        let Some(place) = &mut self.place else { return };
        let map = &mut place.land.map;
        let inside = |v: u32, size: i32| (v as i32).clamp(0, size);
        for x in inside(from.0, map.width)..=inside(to.0, map.width) {
            for y in inside(from.1, map.height)..=inside(to.1, map.height) {
                if let Some(cell) = map.cell_mut((x, y)) {
                    cell.event = event as i32;
                }
            }
        }
        place.player.settle(map);
        let ((ax, az), (bx, bz)) = (
            map.centre((from.0 as i32, from.1 as i32)),
            map.centre((to.0 as i32, to.1 as i32)),
        );
        let (x, z) = ((ax + bx) / 2.0, (az + bz) / 2.0);
        if effect > 0 {
            let start = Start::at(effect, Vec3::new(x, map.ground(x, z), z), GENERAL);
            self.shows.effects.start(start);
        }
    }

    /// The menu of the piece under the mouse. Gives whether there is one.
    pub(super) fn furniture_menu(&mut self, tables: &Tables, text: &Text) -> bool {
        let under = self.under_mouse();
        let Some(id) = under.filter(|id| self.garden.pieces.contains_key(id)) else {
            return false;
        };
        self.menu_of_piece(id, tables, text);
        true
    }

    pub(super) fn menu_of_piece(&mut self, id: u32, tables: &Tables, text: &Text) {
        let Some(piece) = self.garden.pieces.get(&id) else {
            return;
        };
        let row = |key: &str, n| (self.texts.get(key).to_owned(), n);
        let mut rows = Vec::new();
        let known = tables.more.furniture.get(&piece.item);
        let class = tables.items.get(&piece.item).map_or(0, |item| item.class);
        let seats = known.is_some_and(|row| !row.seats.is_empty());
        match self.garden.sitting.get(&self.id) {
            None if seats || matches!(class, 0x56..=0x58) => {
                rows.push(row("GAME_RMENU_FURNITURE_RIDE", RIDE))
            }
            Some((on, _)) if *on == id => rows.push(row("GAME_RMENU_FURNITURE_GETOFF", GET_OFF)),
            _ => {}
        }
        let used = match class {
            0x54 | 0x55 => "GAME_RMENU_NPC_ACCESS",
            0x56..=0x58 => "GAME_RMENU_RIDEPET_ACCESS",
            _ => "GAME_RMENU_FURNITURE_ACCESS",
        };
        rows.push(row(used, USE));
        if self.garden.own {
            rows.push(row("GAME_RMENU_FURNITURE_REPLACE", REARRANGE));
            rows.push(row("GAME_RMENU_FURNITURE_REMOVE", TAKE_AWAY));
        }
        // What nobody ever bumps into has no such row.
        if !known.is_some_and(|row| row.passable) {
            rows.push(match self.garden.passable(id, tables) {
                true => row("GAME_RMENU_FURNITURE_THROUGH_OFF", BLOCK),
                false => row("GAME_RMENU_FURNITURE_THROUGH_ON", PASS),
            });
        }
        self.garden.chosen = id;
        self.choose_from(MENU, rows, text);
    }

    /// A row of one of those menus.
    pub(super) fn choose_for_piece(
        &mut self,
        menu: u16,
        row: u32,
        tables: &Tables,
        text: &Text,
    ) -> Option<Vec<u8>> {
        let id = self.garden.chosen;
        let piece = self.garden.pieces.get(&id)?;
        match (menu, row) {
            (SEATS, seat) => return Some(wire::sit(id, Some(seat))),
            (_, RIDE) => {
                let rows = match saddles(piece.item, tables) {
                    Some(sets) => {
                        let seats = (0..).zip(sets).filter(|(_, set)| *set > 0);
                        // The table names the second place twice and the third not at all.
                        let name = |n| match n {
                            2 => "GAME_RMENU_FURNITURE_RIDE_POS1".to_owned(),
                            n => format!("GAME_RMENU_FURNITURE_RIDE_POS{n}"),
                        };
                        let row = |(n, _)| (self.texts.get(&name(n)).to_owned(), n);
                        seats.map(row).collect()
                    }
                    None => {
                        let seats = tables.more.furniture.get(&piece.item).map(|r| &r.seats);
                        let seats = seats.into_iter().flatten().zip(0..);
                        let seats = seats.filter(|((motion, _), _)| *motion > 0);
                        seats.map(|((_, name), n)| (name.clone(), n)).collect()
                    }
                };
                self.choose_from(SEATS, rows, text);
            }
            (_, GET_OFF) => return Some(wire::sit(id, None)),
            (_, USE) => return Some(wire::use_piece(id)),
            (_, REARRANGE) => {
                let (item, turn, [x, y, z]) = (piece.item, piece.turn, piece.at.map(f32::from));
                let ground = self.place.as_ref()?.land.map.ground(x, z);
                self.stop_placing();
                self.others.get_mut(&id)?.1.fight.fades = true;
                let place = (Vec3::new(x, y, z), turn, y - ground);
                self.start_placing(What::Piece(id), item, place, tables);
            }
            (_, TAKE_AWAY) => return Some(wire::take_away(id)),
            (_, BLOCK | PASS) => {
                self.garden.passes.insert(id, row == PASS);
            }
            _ => {}
        }
        None
    }

    /// Whoever takes a click. One on furniture is for the ground behind it (`0x91b8a0`, `0x8e5020`).
    pub(super) fn partner_under_mouse(&self) -> Option<u32> {
        let under = self.under_mouse();
        under.filter(|id| !self.garden.pieces.contains_key(id))
    }

    /// Over furniture the pointer stays as it is (`0x915610`).
    pub(super) fn on_furniture(&self, tables: &Tables) -> bool {
        !self.desktop.covered()
            && self.item_under_mouse(tables).is_none()
            && (self.target_under_mouse()).is_some_and(|id| self.garden.pieces.contains_key(&id))
    }

    /// Whether the mouse is on this piece, which then shows its name.
    pub(super) fn under_furniture(&self, actor: &Actor) -> bool {
        let under = self.under_mouse().and_then(|id| self.others.get(&id));
        !self.desktop.covered() && under.is_some_and(|(_, a)| std::ptr::eq(a, actor))
    }

    pub(super) fn update_garden(&mut self, dt: f32) {
        self.garden.ship.update(dt);
        let pressed = self.mouse.pressed.is_some();
        // A click gets the player up at once (`0x911850`).
        if let Some(climbs) = &mut self.garden.climbs {
            *climbs += dt;
            if pressed && *climbs > FADE_SECONDS {
                self.garden.climbs = None;
                self.fade.cover_in(FADE_SECONDS);
            }
        }
        let Some(flight) = &mut self.garden.flight else {
            return;
        };
        match flight.update(dt, pressed, &mut self.shows.effects) {
            Some(Turn::Light(seconds)) => self.fade.show_in(seconds),
            Some(Turn::Dark(seconds)) => self.fade.cover_in(seconds),
            None => {}
        }
        self.camera.watched = Some((flight.eye(), TARGET));
        if flight.over() {
            self.garden.flight = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn furniture_turns_around_x_first() {
        let up = turned_by([90, 90, 0]) * Vec3::Y;
        // X lays it down to the north, then Y turns that to the east.
        assert!(up.distance(Vec3::X) < 1e-5, "{up}");
    }
}
