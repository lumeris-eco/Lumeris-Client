//! The part of the map screen about missions, navigation through events and walking on its own.
//!
//! From eco.exe: the arrow `0x8f2690` and `0x8d2fd0`, the mark on an NPC `0x904520`. Where walking starts: anywhere `0x895670`, the map of the world
//! `0x78ddf0` and `0x786a40`, the small map `0x78dc70`, the quest `0x7abe00`.

use super::*;
use crate::adverts::{self, Adverts};
use crate::autorun::{self, End, Order as Step, Panel, Run};
use crate::gifts::{self, Gifts};
use crate::icons;
use crate::journey::{Deed as Wish, Goal};
use crate::missions::{self, Missions};
use crate::navi::{self, Navi};
use crate::note::{self, Note};
use crate::quests::fill;
use crate::roads::{NO_WAYS, NOT_FOUND, OTHER_WORLD, SAME_MAP, Ways, walks};
use crate::select::facing;
use crate::social_ui::Choice;
use crate::text::BROWN;
use crate::ui::{Sheet, Sprite, question};
use eco_protocol::journey::Journey as Told;
use eco_protocol::quest::RUNNING;

const ARROW: u32 = 1802;
const ON_NPC: u32 = 1800;
/// The menu of maps in one place of the map of the world.
const MAPS: u16 = 0x540;
/// The menu of a monster.
const GUIDE: u16 = 0x542;
const RED: u32 = 0xFF_0000;
const PINK: u32 = 0xFF_00FF;

#[derive(Default)]
pub struct Journey {
    pub missions: Missions,
    navi: Navi,
    gifts: Gifts,
    adverts: Adverts,
    pub(super) note: Note,
    pub(super) run: Run,
    panel: Panel,
    /// What waits for the next frame, which knows the letters.
    later: Vec<Wish>,
    /// Effects that show the way: beside the player, and on an NPC.
    arrow: Option<u32>,
    marked: Option<(u32, u32)>,
}

pub fn owns(window: u16) -> bool {
    let all: [&[u16]; 6] = [
        &missions::WINDOWS,
        &navi::WINDOWS,
        &autorun::WINDOWS,
        &gifts::WINDOWS,
        &adverts::WINDOWS,
        &note::WINDOWS,
    ];
    all.iter().any(|windows| windows.contains(&window))
}

impl Journey {
    /// Effects are gone with the last map.
    pub fn leave(&mut self) {
        (self.arrow, self.marked) = (None, None);
        self.run.leave();
    }

    /// Gives a picture back that is for somebody else.
    pub fn loaded(
        &mut self,
        which: &gallery::Picture,
        picture: Option<Texture>,
    ) -> Option<Texture> {
        self.navi.loaded(which, picture)
    }
}

/// Of the map that is there.
fn ways<'a>(place: &'a Place, map: u32, tables: &Tables) -> Ways<'a> {
    let npcs = tables.npcs.iter().filter(|n| n.map == map);
    Ways::new(
        &place.land.map,
        &place.land.nodes,
        npcs.map(|n| (n.id, n.cell)),
    )
}

/// Whether the window for walking has a place for it (`0x64c5d0`, `0x64f3f0`), which no map inside or below another has.
pub(super) fn on_map(map: u32, tables: &Tables) -> bool {
    tables.atlas.place(map, map / 1_000_000 % 10).is_some()
}

impl Field {
    pub(super) fn hear_journey(&mut self, mut news: Told, tables: &Tables) {
        let (journey, bonds) = (&mut self.journey, &self.company.circle.bonds);
        match &mut news {
            // `0x85dc00`
            Told::Adverts { rows, .. } => {
                rows.retain(|row| !bonds.blocks(&row.name));
                let texts = rows.iter_mut().flat_map(|r| [&mut r.title, &mut r.text]);
                for text in texts.filter(|text| self.hud.forbids(text)) {
                    *text = self.texts.get("GAME_NGWORD_CAUTION").to_owned();
                }
            }
            // Who is blocked is refused at once (`0x85d840`).
            Told::WantsToJoin(person, name) if bonds.blocks(name) => {
                let answer = eco_protocol::journey::let_join(false, *person, name);
                journey.later.push(Wish::Send(answer));
                return;
            }
            _ => {}
        }
        let deeds = journey
            .navi
            .hear(&news, &mut self.desktop, &tables.lore.guide);
        journey.later.extend(deeds);
        let deed = journey.gifts.hear(&news, &mut self.desktop);
        journey.later.extend(deed);
        journey.later.extend(journey.adverts.hear(&news));
        journey.note.hear(&news);
    }

    /// Gives back a row of the menu that is for something else.
    pub(super) fn open_journey(&mut self, row: u16, tables: &Tables) -> Option<u16> {
        let (journey, desktop) = (&mut self.journey, &mut self.desktop);
        match row {
            menu::MISSION => journey.missions.toggle(desktop),
            menu::MAIL => journey.gifts.toggle(desktop),
            menu::ADVERTS => journey.later.extend(journey.adverts.toggle(desktop)),
            menu::NOTE => journey.note.toggle(desktop),
            menu::EVENTS => {
                let deed = journey.navi.toggle(desktop, &tables.lore.guide);
                journey.later.extend(deed);
            }
            menu::AUTORUN => {
                let can = on_map(self.map, tables);
                journey.later.extend(journey.panel.toggle(desktop, can));
            }
            menu::FACTIONS | menu::RECYCLING => self.toggle_wars(row),
            row => return Some(row),
        }
        None
    }

    pub(super) fn use_journey(
        &mut self,
        command: Command,
        tables: &Tables,
        text: &Text,
    ) -> Vec<Action> {
        let (journey, desktop) = (&mut self.journey, &mut self.desktop);
        let lore = &tables.lore;
        let deeds = match command.0 {
            w if missions::WINDOWS.contains(&w) => {
                (journey.missions).command(command, desktop, &self.bag, &lore.missions)
            }
            w if gifts::WINDOWS.contains(&w) => journey
                .gifts
                .command(command, desktop)
                .into_iter()
                .collect(),
            w if adverts::WINDOWS.contains(&w) => {
                let party = self.company.circle.party.is_some();
                (journey.adverts).command(command, desktop, party, &self.texts)
            }
            w if note::WINDOWS.contains(&w) => {
                let own = (self.map, self.look.level);
                (journey.note).command(command, desktop, own, tables, &self.texts)
            }
            w if navi::WINDOWS.contains(&w) => journey.navi.command(command, desktop, &lore.guide),
            _ => {
                let given = (self.map, tables, &*self.texts);
                let deed = (journey.panel).command(command, desktop, &mut journey.run, given);
                deed.into_iter().collect()
            }
        };
        self.wish(deeds, tables, text)
    }

    /// A row of a menu that was opened with [`Wish::Menu`].
    pub(super) fn chosen(&mut self, menu: u16, row: u32, tables: &Tables) {
        let journey = &mut self.journey;
        let deed = match menu {
            navi::CATEGORIES => journey.navi.turn_to(row as usize, &tables.lore.guide),
            adverts::KINDS | adverts::NEW_KINDS => journey.adverts.turn_to(menu, row),
            icons::TYPES => {
                self.wars.icons.turn_to(row as usize);
                None
            }
            w if note::MENUS.contains(&w) => {
                (journey.note).turn_to(menu, row, &tables.lore.lairs);
                None
            }
            social_ui::OWN_MENU => match row {
                social_ui::POST_ADVERT => {
                    journey.adverts.show_post(&mut self.desktop);
                    None
                }
                social_ui::SHOW_ADVERTS => journey.adverts.show(&mut self.desktop),
                social_ui::NOTE => {
                    journey.note.toggle(&mut self.desktop);
                    None
                }
                social_ui::FACTIONS => {
                    self.toggle_wars(menu::FACTIONS);
                    None
                }
                social_ui::RECYCLING => {
                    self.toggle_wars(menu::RECYCLING);
                    None
                }
                _ => {
                    let can = on_map(self.map, tables);
                    journey.panel.toggle(&mut self.desktop, can)
                }
            },
            crate::recipe_ui::CATALOGUE => {
                self.crafts.recipes.choose(row as usize, tables);
                None
            }
            // `0x91d590`: an open one closes.
            GUIDE if self.desktop.window(note::WINDOW).is_some() => {
                journey.note.toggle(&mut self.desktop);
                None
            }
            GUIDE => {
                // The search is by the name, so any monster of that name will do.
                let name = self.others.get(&row).map(|(_, one)| &one.name);
                let mut monsters = tables.monsters.iter();
                let monster = monsters.find(|(_, m)| Some(&m.name) == name);
                if let Some((&id, _)) = monster {
                    journey.note.look_up(1, id);
                }
                None
            }
            menu if super::gear::owns(menu) => {
                self.gear.choose(menu, row, &mut self.desktop);
                None
            }
            menu => Some(Wish::Route(row, menu != autorun::MAPS)),
        };
        self.journey.later.extend(deed);
    }

    /// The menu of a monster (`0x916d40`).
    pub(super) fn guide_menu(&mut self, text: &Text) {
        let under = self.under_mouse();
        let monster = |id: &u32| {
            let one = self.others.get(id);
            one.is_some_and(|(_, one)| matches!(one.kind, Kind::Monster { .. }))
        };
        let bound = self.own.fight.words[0] & fight::OUT_OF_BODY != 0;
        if let Some(id) = under.filter(|id| monster(id) && !bound) {
            let row = |key: &str, choice| (self.texts.get(key).to_owned(), BROWN, choice);
            let mut rows = vec![row("GAME_RMENU_DISPDATA", Choice::Panel(id))];
            // Not for those that fight for somebody (`0x916350`).
            if !(110_000..120_000).contains(&id) {
                rows.push(row("GAME_RMENU_MONSTERGUIDE", Choice::Journey(GUIDE, id)));
            }
            self.company.ui.open_menu(rows, &mut self.desktop, text);
        }
    }

    fn wish(&mut self, deeds: Vec<Wish>, tables: &Tables, text: &Text) -> Vec<Action> {
        let mut actions = Vec::new();
        for deed in deeds {
            match deed {
                Wish::Send(packet) => actions.push(Action::Send(packet)),
                Wish::Line(key) => self.notice(self.texts.get(key).to_owned()),
                Wish::Message(key) => self.message = Some(self.texts.get(key).to_owned()),
                Wish::Told(key, name) => {
                    self.message = Some(fill(self.texts.get(key), &[&name]));
                }
                Wish::Ask(id, key, name) => {
                    let size = self.desktop.size;
                    let window = question(id, &fill(self.texts.get(key), &[&name]), text, size);
                    self.desktop.open(window);
                }
                Wish::Menu(id, rows) => self.choose_from(id, rows, text),
                Wish::World => {
                    self.open_world();
                    let shut = self.desktop.window(world_map::WORLD).is_none();
                    if shut && std::mem::take(&mut self.journey.note.live) {
                        let key = "GAME_MONSTERGUIDEWND_NOWORLDMAP_ERR";
                        self.message = Some(self.texts.get(key).to_owned());
                    }
                }
                Wish::Whisper(name) => self.with_ui(text, |ui, around| {
                    ui.talk(&name, around.desktop, around.texts, around.text);
                }),
                Wish::Bond(person) => {
                    let bonds = &mut self.company.circle.bonds;
                    bonds.own = (self.me.job, self.me.levels.level);
                    actions.extend(bonds.answer_advert(person).map(Action::Send));
                }
                Wish::LetIn(person, name) => {
                    self.with_ui(text, |ui, around| ui.wants_in(person, &name, around));
                }
                Wish::Walk(goal) => {
                    self.halt(&mut actions);
                    let steps = self.walk_to(goal, tables);
                    self.take_steps(steps, &mut actions);
                }
                Wish::Route(..) if !self.may_walk() => {}
                Wish::Route(map, asks) => {
                    self.halt(&mut actions);
                    let found = self.with_run(tables, |run, place| run.find(place, map));
                    if let Some(Err(key)) = found {
                        self.notice(self.texts.get(key).to_owned());
                    }
                    let journey = &mut self.journey;
                    journey.panel.show(&journey.run, &tables.lore.roads);
                    if asks && journey.run.target().is_some() {
                        actions.extend(self.ask_to_go(map, tables, text));
                    }
                }
                Wish::Go => {
                    if self.may_walk() {
                        // An attack may have begun since the question.
                        actions.extend(self.walk_off().into_iter().map(Action::Send));
                        let steps = self.with_run(tables, Run::begin);
                        self.take_steps(steps.unwrap_or_default(), &mut actions);
                    }
                }
            }
        }
        actions
    }

    fn ask_to_go(&mut self, map: u32, tables: &Tables, text: &Text) -> Vec<Action> {
        let name = self.texts.map(map);
        let key = "GAME_ROUTESEARCH_WORLD_CONFIRM";
        self.wish(vec![Wish::Ask(autorun::ROUTE_BOX, key, name)], tables, text)
    }

    fn with_run<T>(
        &mut self,
        tables: &Tables,
        act: impl FnOnce(&mut Run, &autorun::Place) -> T,
    ) -> Option<T> {
        let place = self.place.as_ref()?;
        let given = autorun::Place {
            ways: &ways(place, self.map, tables),
            land: &place.land.map,
            roads: &tables.lore.roads,
            atlas: &tables.atlas,
            map: self.map,
            own: place.player.walker.cell(),
        };
        Some(act(&mut self.journey.run, &given))
    }

    /// `0x914950`
    fn may_walk(&self) -> bool {
        !self.busy() && !self.bound() && !self.trade.open() && self.event.can_start()
    }

    fn halt(&mut self, actions: &mut Vec<Action>) {
        // `0x895670`, `0x64ee90` and `0x78dc70` give up the fight first, which would lead it elsewhere.
        actions.extend(self.walk_off().into_iter().map(Action::Send));
        let steps = self.journey.run.stop();
        self.take_steps(steps, actions);
        if let Some(place) = &mut self.place {
            let packet = place.player.stop(&place.land.map);
            actions.extend(packet.map(Action::Send));
        }
    }

    fn take_steps(&mut self, steps: Vec<Step>, actions: &mut Vec<Action>) {
        for step in steps {
            match step {
                Step::Effect(number) => {
                    let start = Start::on(number, self.id, GENERAL);
                    self.shows.effects.start(start);
                }
                Step::Line(key) => self.notice(self.texts.get(key).to_owned()),
                Step::Talk(npc) => {
                    let packets = self.talk(npc);
                    actions.extend(packets.into_iter().map(Action::Send));
                }
                Step::Walk(cell) => {
                    self.hunt.order = Order::None;
                    if let Some(place) = &mut self.place {
                        place.player.go(place.land.map.centre(cell).into());
                    }
                }
                Step::Touch => {
                    let place = self.place.as_ref();
                    let map = place.map(|p| (&p.land.map, p.player.walker.cell()));
                    let event = map.and_then(|(map, at)| map.cell(at)).map(|c| c.event);
                    let event = event.map(|event| Action::Send(map::touch(event as u32)));
                    actions.extend(event);
                }
            }
        }
    }

    fn walk_to(&mut self, goal: Goal, tables: &Tables) -> Vec<Step> {
        let nodes = self
            .place
            .as_ref()
            .is_some_and(|p| !p.land.nodes.is_empty());
        if !walks(self.map) || !nodes {
            return vec![Step::Line(NO_WAYS)];
        }
        if !self.may_walk() {
            return Vec::new();
        }
        let (whole, same) = tables.lore.roads.whole(goal.map);
        // Where the NPC stands, if nobody says where to go.
        let npc = goal
            .npc
            .and_then(|id| tables.npcs.iter().find(|n| n.id == id));
        let cell = goal.cell.or(npc.map(|n| n.cell)).filter(|_| same);
        let end = cell.map(|cell| End {
            cell,
            npc: goal.npc,
            snaps: goal.npc.is_none(),
        });
        self.journey.run.end = end;
        if whole == self.map || goal.map == self.map {
            if end.is_none() {
                return vec![Step::Line(SAME_MAP)];
            }
        } else if let Some(Err(key)) = self.with_run(tables, |run, place| run.find(place, whole)) {
            return vec![Step::Line(key)];
        }
        let journey = &mut self.journey;
        journey.panel.show(&journey.run, &tables.lore.roads);
        self.with_run(tables, Run::begin).unwrap_or_default()
    }

    /// A place of the map of the world was clicked.
    pub(super) fn go_to_place(&mut self, place: u32, tables: &Tables, text: &Text) -> Vec<Action> {
        let wish = if !walks(self.map) {
            Wish::Line(NO_WAYS)
        } else if place / 1_000_000 != self.map / 1_000_000 {
            Wish::Line(OTHER_WORLD)
        } else {
            tables.lore.roads.choose(place, MAPS, true)
        };
        self.wish(vec![wish], tables, text)
    }

    /// The small map was clicked.
    pub(super) fn go_to_cell(&mut self, tables: &Tables, text: &Text) -> Vec<Action> {
        let mut actions = Vec::new();
        if !walks(self.map) {
            return self.wish(vec![Wish::Line(NO_WAYS)], tables, text);
        }
        let own = self.place.as_ref().map(|p| p.player.walker.cell());
        let cell = own.and_then(|own| self.hud.under_mouse(&mut self.desktop, own));
        let Some(cell) = cell.filter(|_| self.may_walk()) else {
            return actions;
        };
        self.halt(&mut actions);
        let refused = self.with_run(tables, |run, place| {
            let cell = place.ways.snapped(cell);
            let at = (place.map, place.own);
            let found = place.ways.to_cell(place.roads, at, cell, true, place.atlas);
            run.end = found.is_ok().then_some(End {
                cell,
                npc: None,
                snaps: false,
            });
            found.err()
        });
        actions.extend(match refused.flatten() {
            Some(key) => self.wish(vec![Wish::Line(key)], tables, text),
            None => {
                let key = "GAME_ROUTESEARCH_CONFIRM";
                let ask = Wish::Ask(autorun::START_BOX, key, String::new());
                self.wish(vec![ask], tables, text)
            }
        });
        actions
    }

    pub(super) fn go_to_quest(&mut self, tables: &Tables, text: &Text) -> Vec<Action> {
        let mut actions = Vec::new();
        self.halt(&mut actions);
        let nodes = self
            .place
            .as_ref()
            .is_some_and(|p| !p.land.nodes.is_empty());
        let task = self.company.quests.shown(&self.company.tasks);
        let roads = &tables.lore.roads;
        let home = |i: usize| {
            let npc = tables
                .npcs
                .iter()
                .find(|n| Some(n.id) == task.map(|t| t.npcs[i]));
            npc.map(|n| n.map)
        };
        let carries = |kind, need: u32| {
            let items = self
                .bag
                .items
                .iter()
                .filter(|i| i.kind == kind && (2..=5).contains(&i.place));
            items.map(|i| u32::from(i.count)).sum::<u32>() >= need
        };
        let maps: Vec<u32> = match task {
            Some(task) if task.state == RUNNING => match tables.quests.kind(task.id) {
                1 => task.maps.to_vec(),
                4 => {
                    let mut goods = task.things.iter().zip(&task.need);
                    let all = goods.all(|(kind, need)| *kind == 0 || carries(*kind, *need));
                    home(if all { 2 } else { 1 }).into_iter().collect()
                }
                _ => return actions,
            },
            Some(_) => home(0).into_iter().collect(),
            None => return actions,
        };
        let maps = maps.into_iter().filter(|&map| map > 0);
        let maps: Vec<u32> = maps.map(|map| roads.whole(map).0).collect();
        let wish = if !walks(self.map) || !nodes {
            Wish::Line(NO_WAYS)
        } else if maps.contains(&self.map) {
            Wish::Line(SAME_MAP)
        } else {
            let cost = |&map: &u32| {
                let found =
                    self.with_run(tables, |run, place| run.find(place, map).map(|()| run.cost));
                Some((found?.ok()?, map))
            };
            let best = maps.iter().filter_map(cost).min();
            best.map_or(Wish::Line(NOT_FOUND), |(_, map)| Wish::Route(map, true))
        };
        actions.extend(self.wish(vec![wish], tables, text));
        actions
    }

    /// The next step of whoever walks on its own.
    fn run_on(&mut self, tables: &Tables, actions: &mut Vec<Action>) {
        let Some(place) = &self.place else { return };
        if !self.journey.run.active() {
            return;
        }
        let walker = &place.player.walker;
        let goes = walker.gait.map(|_| walker.goal(&place.land.map));
        let steps = self.with_run(tables, |run, place| run.update(place, goes));
        self.take_steps(steps.unwrap_or_default(), actions);
    }

    pub(super) fn update_journey(&mut self, dt: f32, tables: &Tables, text: &Text) -> Vec<Action> {
        self.journey.missions.update(dt);
        self.point_the_way(tables);
        let later = std::mem::take(&mut self.journey.later);
        let mut actions = self.wish(later, tables, text);
        self.run_on(tables, &mut actions);
        actions
    }

    /// The arrow stands where the player does and points to the cell of the step (`0x6c6d20`, `0x6c6e10`).
    fn point_the_way(&mut self, tables: &Tables) {
        let Some(place) = &self.place else { return };
        let (map, effects) = (&place.land.map, &mut self.shows.effects);
        let journey = &mut self.journey;
        let step = journey.navi.step(&tables.lore.guide);
        let here = |there: u32| {
            let inside = self.map / 10_000_000 == 5 && (there..=there + 999).contains(&self.map);
            there > 0 && (there == self.map || inside)
        };
        let to = step.filter(|s| s.cell != (0, 0) && here(s.map));
        match to {
            Some(step) => {
                let own = place.player.walker.position(map);
                let (x, z) = map.centre(step.cell);
                let yaw = facing(Vec3::new(x, 0.0, z), own.with_y(0.0)) as f32;
                let handle = journey.arrow.filter(|&h| effects.runs(h));
                let handle =
                    handle.unwrap_or_else(|| effects.start(Start::at(ARROW, own, GENERAL)));
                if let Some(place) = effects.place(handle) {
                    (*place.0, *place.1) = (own, yaw.to_radians());
                }
                journey.arrow = Some(handle);
            }
            None => journey
                .arrow
                .take()
                .into_iter()
                .for_each(|h| effects.stop(h)),
        }
        let npc = step
            .map(|s| s.npc)
            .filter(|npc| self.others.contains_key(npc));
        let marked = journey
            .marked
            .filter(|&(id, h)| Some(id) == npc && effects.runs(h));
        if marked.is_none() {
            let before = journey.marked.take();
            before.into_iter().for_each(|(_, h)| effects.stop(h));
            let start = |npc| (npc, effects.start(Start::on(ON_NPC, npc, GENERAL)));
            journey.marked = npc.map(start);
        }
    }

    /// Fills the windows just before they are drawn.
    pub(super) fn prepare_journey(&mut self, painter: &mut Painter, tables: &Tables) {
        let Some(place) = &self.place else { return };
        let (journey, desktop) = (&mut self.journey, &mut self.desktop);
        if !on_map(self.map, tables) {
            desktop.close(autorun::WINDOW);
        }
        let texts = &*self.texts;
        let missions = &mut journey.missions;
        missions.prepare(&self.bag, desktop, tables, texts, painter);
        let about = (tables, texts, &self.loader);
        (journey.gifts).prepare(desktop, &mut self.stock, about, painter);
        journey.adverts.prepare(desktop, texts, painter);
        let deed = (journey.note).prepare(self.map, desktop, (tables, texts), painter);
        journey.later.extend(deed);
        let lore = &tables.lore;
        let nodes = !place.land.nodes.is_empty();
        let leads = |map| nodes && lore.roads.leads_to(lore.roads.whole(map).0);
        let given = (&lore.guide, texts, &self.loader);
        journey.navi.prepare(desktop, given, painter, leads);

        let (run, world) = (&journey.run, &mut self.company.world);
        let step = journey.navi.step(&lore.guide).map(|s| (s.world, RED));
        let mission = journey.missions.target(tables).map(|map| (map, PINK));
        let route = run.target().map(|map| (map, RED));
        let goals = [route, step, mission].into_iter().flatten();
        world.goals = goals
            .map(|(map, color)| (tables.atlas.known(map), color))
            .collect();
        world.lairs = journey.note.homes(&lore.lairs);
        if let Some(cell) = run.goal() {
            self.hud.marks[1].push(hud::Mark {
                sprite: Sprite(Sheet::Frames, [129, 84, 12, 12]),
                cell,
                tip: String::new(),
            });
        }
        if desktop.window(autorun::WINDOW).is_none() && !journey.panel.opens {
            return;
        }
        let walker = &place.player.walker;
        let here = world_map::Here {
            map: self.map,
            cell: walker.cell(),
            degrees: walker.degrees(),
        };
        let given = autorun::Place {
            ways: &ways(place, self.map, tables),
            land: &place.land.map,
            roads: &lore.roads,
            atlas: &tables.atlas,
            map: self.map,
            own: walker.cell(),
        };
        let picture = world.borrow(self.map / 1_000_000 % 10, desktop, &self.loader);
        let about = (walker.speed, self.look.race, self.dt);
        let light = (picture, world.light());
        let words = (tables, texts);
        (journey.panel).prepare(run, &given, &here, about, light, desktop, words, painter);
    }
}

#[cfg(test)]
mod tests {
    use super::guests::tests::{RANGES, playing};
    use super::*;

    /// Otherwise the icons at the edge lie over the questions of autorun, and their clicks go there.
    #[test]
    fn the_icons_at_the_edge_have_numbers_of_their_own() {
        assert!(!crate::edge::WINDOWS.into_iter().any(owns));
    }

    #[test]
    fn a_tab_of_the_world_map_shows_another_world() {
        let data = std::path::Path::new("../../data");
        let mut wardrobe = crate::character::Wardrobe::open(data).unwrap();
        let renderer = crate::viewer::tests::renderer(&mut wardrobe);
        let tables = Tables::open(data).unwrap();
        let text = Text::open(crate::text::LINE).unwrap();
        let mut field = playing(&tables, &renderer);
        let window = world_map::WORLD;
        let (desktop, texts) = (&mut field.desktop, &field.texts);
        field.company.world.toggle(field.map, true, desktop, texts);
        desktop.mouse_move(250, 92);
        desktop.mouse_down();
        let tab = desktop.mouse_up().unwrap();
        assert_eq!(tab, (window, 0xB95));
        assert!(field.command(tab, &tables, &text).is_empty());
        assert!(field.desktop.window(window).is_some());
        field.command((window, CLOSE), &tables, &text);
        assert!(field.desktop.window(window).is_none());
    }

    #[test]
    fn autorun_ends_the_fight() {
        let data = std::path::Path::new("../../data");
        let mut wardrobe = crate::character::Wardrobe::open(data).unwrap();
        let renderer = crate::viewer::tests::renderer(&mut wardrobe);
        let tables = Tables::open(data).unwrap();
        let text = Text::open(crate::text::LINE).unwrap();
        let mut field = playing(&tables, &renderer);
        let spot = Spot {
            cell: (134, 140),
            direction: 0,
        };
        let map = &field.place.as_ref().unwrap().land.map;
        let monster = Actor::new(Kind::Monster {
            level: 1,
            color: None,
        });
        field.others.insert(5, (Walker::new(map, spot), monster));
        field.attack(5, None, &tables);
        assert!(field.hunt.lock);
        let there = Goal {
            map: field.map,
            npc: None,
            cell: Some((120, 140)),
        };
        let sent = field.wish(vec![Wish::Walk(there)], &tables, &text);
        let peace = |a: &Action| matches!(a, Action::Send(p) if p[..] == [0x0F, 0xA5, 0]);
        assert_eq!(sent.iter().filter(|a| peace(a)).count(), 1);
        (0..20).for_each(|_| _ = field.update(0.03, &tables, RANGES, &text));
        assert!(field.journey.run.on() && field.hunt.target.is_none());
    }
}
