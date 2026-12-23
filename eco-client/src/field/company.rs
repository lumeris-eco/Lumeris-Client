//! The part of the map screen that is about other players: what they say and ask, the right button on them, and what the
//! player types with a slash.
//!
//! From eco.exe: saying something `0x883c40`, the right button `0x91b8a0` and `0x9160c0`, words `0x88ab40`, turning `0x888b20`, walking
//! or running `0x81ab30`, keys with Ctrl and Alt `0x91aa50`.

use super::*;
use crate::balloon::{self, Balloons, Head, Shown};
use crate::boosts::Boosts;
use crate::hud::{EMOTION, JOB, JOBS, MODE, ROOM};
use crate::places::{self, Places};
use crate::quests::{self, Quests, Tasks};
use crate::search::Search;
use crate::social::{Asked, Circle, Effect, Person};
use crate::social_ui::{self, Around, SocialUi};
use crate::words::{PACE, SIT, Word};
use crate::world_map::{Here, WorldMap};
use crate::worn::Worn;
use eco_protocol::quest::Quest;
use eco_protocol::social::{self, Request, Social};
use winit::keyboard::Key;

const WHISPER_CHAT: i32 = -4;
const WHISPER_SOUND: u32 = 2070;
/// Mode of the chat line that whispers.
const WHISPER: usize = 3;
/// How high signs are.
pub(super) const SIGN_HEIGHT: f32 = 160.0;

#[derive(Default)]
pub struct Company {
    balloons: Balloons,
    pub circle: Circle,
    pub ui: SocialUi,
    pub worn: Worn,
    pub(super) tasks: Tasks,
    pub(super) quests: Quests,
    pub world: WorldMap,
    /// Questions that wait for the next frame, which knows the letters.
    asked: Vec<Asked>,
    /// Whispers that open a window, for the same reason.
    whispers: Vec<(String, String)>,
    /// From the settings.
    pub shown: Shown,
    /// The right button came up where it went down.
    pub clicked: bool,
    /// A row of the menu that was asked for with words.
    pub row: Option<u16>,
    /// The own emotion that was shown last.
    emotion: Option<u32>,
    pub search: Search,
    pub boosts: Boosts,
}

impl Company {
    /// Another map.
    pub fn leave(&mut self, own: u32) {
        self.balloons.leave(own);
    }

    /// What is said by the system in large letters.
    pub fn announce(&mut self, actor: i32, text: &str) {
        self.balloons.announce(actor, text, self.shown.letter);
    }

    pub fn say(&mut self, actor: u32, text: &str, party: bool) {
        let color = if party { balloon::PARTY } else { 0xFFFF_FFFF };
        self.balloons.say(actor, text, color, self.shown.letter);
    }

    pub fn shop_of(&self, actor: u32) -> Option<&str> {
        self.balloons.shop_of(actor)
    }

    /// What is also of use here.
    pub fn overhear(&mut self, news: &News, own: u32) {
        match news {
            News::Info(info) => {
                // Whoever is blocked says nothing over the head either (`0x851c60`).
                let heard = !self.circle.bonds.blocks(&info.character.name);
                let shown = |text: &String| if heard { text.clone() } else { String::new() };
                let (button, title) = &info.shop;
                self.balloons.sign(info.actor, shown(&info.sign));
                self.balloons.shop(info.actor, *button, shown(title));
                self.circle.bonds.see(info.person, info.standing, info.bond);
            }
            News::Me(me) => self.circle.me = me.person,
            News::Vanish(actor) if *actor != own => {
                self.balloons.forget(*actor);
            }
            _ => {}
        }
    }
}

impl Field {
    /// Something about other players.
    pub(super) fn hear_social(&mut self, social: Social, tables: &Tables) -> Vec<Action> {
        match social {
            Social::Sign { actor, mut text } => {
                if self.is_blocked(actor) {
                    text.clear();
                }
                if !self.hud.forbids(&text) {
                    self.company.balloons.sign(actor, text);
                }
            }
            Social::Shop {
                actor,
                button,
                title,
            } => {
                let title = if self.hud.forbids(&title) || self.is_blocked(actor) {
                    String::new()
                } else {
                    title
                };
                self.company.balloons.shop(actor, button, title);
            }
            Social::PartyOf { actor, name } => {
                if let Some((_, someone)) = self.others.get_mut(&actor) {
                    someone.party = name;
                } else if actor == self.id {
                    self.own.party = name;
                }
            }
            Social::RingOf { actor, name } => {
                if let Some((_, someone)) = self.others.get_mut(&actor) {
                    someone.ring = name;
                } else if actor == self.id {
                    self.own.ring = name;
                }
            }
            // Of the same number as its effect (`0x8672b0`).
            Social::Emotion { actor, emotion } => {
                if tables.words.emotions.iter().any(|e| e.id == emotion) {
                    let effects = &mut self.shows.effects;
                    let handle = effects.start(Start::on(emotion, actor, 0));
                    if actor == self.id {
                        self.company.emotion = Some(handle);
                    }
                }
            }
            Social::Whisper { ref name, ref text }
                if self.hud.forbids(text) || self.company.circle.bonds.blocks(name) => {}
            Social::Found { result: 0, person } => {
                let deed = self.company.ui.found(person);
                return match deed {
                    Some(social_ui::Deed::Login(packet)) => vec![Action::Login(packet)],
                    Some(social_ui::Deed::Send(packet)) => vec![Action::Send(packet)],
                    _ => Vec::new(),
                };
            }
            Social::Found { result, .. } => {
                let key = format!("GAME_SMSG_FRIEND_INVITE_ERR{result}");
                self.notice(self.texts.get(&key).to_owned());
            }
            social => {
                if let Social::Member { .. } | Social::Online { .. } | Social::At { .. } = social {
                    self.company.ui.party_changed();
                }
                let Company { circle, worn, .. } = &mut self.company;
                match worn.hear(social, &mut self.desktop, &self.texts) {
                    Ok(None) => {}
                    Ok(Some(key)) => self.notice(self.texts.get(key).to_owned()),
                    Err(social) => {
                        for effect in circle.hear(social, &self.texts) {
                            self.affect(effect);
                        }
                    }
                }
            }
        }
        Vec::new()
    }

    pub(super) fn is_blocked(&self, actor: u32) -> bool {
        let someone = self.others.get(&actor);
        someone.is_some_and(|(_, a)| self.company.circle.bonds.blocks(&a.name))
    }

    pub(super) fn hear_quest(&mut self, quest: Quest, tables: &Tables) -> Vec<Action> {
        self.company.quests.hear(&quest);
        let Some(quest) = self.company.tasks.hear(quest) else {
            return Vec::new();
        };
        let Some(quest) = self.journey.missions.hear(quest) else {
            return Vec::new();
        };
        if let Quest::Monsters(ids) = quest {
            if ids.is_empty() {
                self.message = Some(self.texts.get("GAME_MOBSEARCH_LIST_ERR").to_owned());
                return Vec::new();
            }
            let search = &mut self.company.search;
            search.open(ids, &mut self.desktop, tables, &self.texts);
            return Vec::new();
        }
        if let Some(key) = self.company.world.hear(quest) {
            self.notice(self.texts.get(key).to_owned());
        }
        Vec::new()
    }

    pub(super) fn use_quests(
        &mut self,
        command: Command,
        tables: &Tables,
        text: &Text,
    ) -> Vec<Action> {
        if command.1 == quests::AUTORUN {
            return self.go_to_quest(tables, text);
        }
        if let Some(n @ 0..3) = command.1.checked_sub(quests::NOTES) {
            let task = self.company.quests.shown(&self.company.tasks);
            let monster = task.map(|task| task.things[usize::from(n)]);
            if let Some(monster) = monster {
                self.journey.note.look_up(1, monster);
            }
            return Vec::new();
        }
        let desktop = &mut self.desktop;
        let Company { quests, tasks, .. } = &mut self.company;
        match quests.command(command, tasks, desktop, &tables.quests) {
            Some(quests::Deed::Send(packet)) => vec![Action::Send(packet)],
            Some(quests::Deed::World) => {
                self.open_world();
                Vec::new()
            }
            None => Vec::new(),
        }
    }

    /// Windows go where they were, and those that were open open again (`0x76a920`).
    pub fn remember(&mut self, places: Places) {
        let open = [
            places::EQUIPMENT,
            places::ITEMS,
            places::SKILLS,
            places::QUEST,
            places::STATUS,
        ];
        let open = open.map(|id| places.was_open(id).then_some(id));
        self.doll.grow(places.folds.equipment);
        self.desktop.remember(places);
        for id in open.into_iter().flatten() {
            match id {
                places::SKILLS => self.book.toggle(&mut self.desktop, &self.texts),
                places::QUEST => self.company.quests.toggle(&mut self.desktop),
                places::STATUS => self.toggle_status(),
                _ => self.stock.toggle(id, &mut self.desktop, &self.texts),
            }
        }
        self.desktop.leave();
    }

    pub(super) fn open_world(&mut self) {
        let (map, has_map) = (self.map, self.can_open_world());
        let (desktop, texts) = (&mut self.desktop, &self.texts);
        self.company.world.toggle(map, has_map, desktop, texts);
    }

    fn affect(&mut self, effect: Effect) {
        match effect {
            Effect::Line(line) => self.notice(line),
            Effect::Said(id, name, text) => self.hud.log(id, &name, &text),
            Effect::Ask(asked) => self.company.asked.push(asked),
            Effect::NotAsked(person) => {
                self.company.asked.retain(|a| a.person != person);
                self.company.ui.not_asked(person, &mut self.desktop);
            }
            Effect::Whisper(name, text, error) => {
                if self.company.ui.heard(&name, &text, error) {
                } else if error {
                    self.notice(text);
                } else if self.company.shown.whispers {
                    self.company.whispers.push((name, text));
                } else {
                    self.hud.log(WHISPER_CHAT, &name, &text);
                }
            }
        }
    }

    /// A member of the party says something to the party: it is also over the head of whoever is here.
    pub(super) fn say_to_party(&mut self, name: &str, text: &str) {
        if !self.company.circle.members.iter().any(|p| p.name == name) {
            return;
        }
        let of = |(id, (_, actor)): (&u32, &(Walker, Actor))| {
            (actor.kind == Kind::Player && actor.name == name).then_some(*id)
        };
        let speaker = self.others.iter().find_map(of);
        if let Some(id) = speaker.or((self.own.name == name).then_some(self.id)) {
            self.company.say(id, text, true);
        }
    }

    /// Who is under the mouse, the own character too; others also by their sign.
    pub(super) fn people_under_mouse(&self) -> Vec<u32> {
        let Some(place) = &self.place else {
            return Vec::new();
        };
        let map = &place.land.map;
        let (eye, [way, ..]) = (self.camera.eye(), self.rays());
        let own = (&self.id, &place.player.walker, &self.own);
        let sign = self.company.balloons.under(self.desktop.cursor, self.id);
        let others = self.others.iter().map(|(id, (w, a))| (id, w, a));
        let players = others.chain([own]).filter(|(id, walker, actor)| {
            actor.kind == Kind::Player
                && (actor.hit(walker.position(map), walker.rotation(), eye, way)
                    || sign == Some(**id))
        });
        players.map(|(id, ..)| *id).collect()
    }

    /// Says a line, or does what its first word stands for.
    pub(super) fn say(
        &mut self,
        mode: usize,
        line: &str,
        tables: &Tables,
        text: &Text,
    ) -> Vec<Action> {
        let Some(word) = tables.words.meaning(line) else {
            // What looks like a command and is none is said aloud (`0x7560a0`).
            let mode = if line.starts_with('/') { 0 } else { mode };
            return self.tell(mode, line).into_iter().collect();
        };
        let send = |packet: Vec<u8>| vec![Action::Send(packet)];
        match word {
            Word::Menu(row) => {
                self.company.row = Some(row);
                return self.command((menu::STRIP, 0), tables, text);
            }
            // One after the other (`0x81aac0`).
            Word::Emotion(id) => {
                let last = self.company.emotion;
                if !last.is_some_and(|last| self.shows.effects.runs(last)) {
                    return send(social::show_emotion(id));
                }
            }
            Word::Motion(PACE, _) => {
                let Some(place) = &mut self.place else {
                    return Vec::new();
                };
                let gait = &mut place.player.gait;
                let (now, key) = match gait {
                    Gait::Run => (Gait::Walk, "GAME_MOVE_STYLE_WALK"),
                    Gait::Walk => (Gait::Run, "GAME_MOVE_STYLE_RUN"),
                };
                *gait = now;
                self.notice(self.texts.get(key).to_owned());
            }
            Word::Motion(motion, repeat) => {
                let mut packets = send(map::act(motion, repeat));
                if motion == SIT {
                    packets.insert(0, Action::Send(social::SIT.to_vec()));
                }
                return packets;
            }
            Word::Where => {
                let cell = self.place.as_ref().map(|p| p.player.walker.cell());
                let (x, y) = cell.unwrap_or_default();
                self.notice(format!("{} ( {x}, {y} )", self.texts.map(self.map)));
            }
            Word::Turn(_) | Word::Face(_) if self.bound() => {}
            Word::Turn(_) | Word::Face(_) => {
                let Some(place) = &mut self.place else {
                    return Vec::new();
                };
                let now = place.player.walker.degrees() / 45;
                let to = match word {
                    Word::Face(to) => to,
                    Word::Turn(by) => now + by,
                    _ => now,
                };
                let packet = place.player.turn((to & 7) * 45, &place.land.map);
                return packet.map(Action::Send).into_iter().collect();
            }
            Word::Skill(name, level) => return self.use_named_skill(&name, level),
            Word::Item(name) => self.use_named_item(&name, tables),
            Word::Mode(mode) => self.hud.chat.mode = mode,
            Word::Job(job) => (self.hud.chat.mode, self.hud.chat.job) = (JOB, job),
            Word::Map => self.hud.next_map(&mut self.desktop),
            Word::Page(page) => self.bar.turn(page),
            Word::Order(mode) => return self.order_partner(mode, tables),
            Word::Together(n) => return self.move_together(n, tables),
            Word::Wait(n) => return self.ask_to_wait(n, tables),
            Word::Special(motion, repeat) => return self.move_specially(motion, repeat),
            Word::Values | Word::Nothing => self.not_here(line),
        }
        Vec::new()
    }

    pub(super) fn not_here(&mut self, what: &str) {
        self.notice(format!("{what}: not in this client yet"));
    }

    /// What the buttons of the chat line open besides (`0x755930`). The line keeps the keys.
    pub(super) fn line_button(&mut self, control: u16, text: &Text) {
        const WHISPERS: u16 = MODE + WHISPER as u16;
        const ROOMS: u16 = MODE + ROOM as u16;
        const JOB_CHAT: u16 = MODE + JOB as u16;
        match control {
            EMOTION => {
                let (ui, desktop) = (&mut self.company.ui, &mut self.desktop);
                return ui.toggle_emotions(desktop, &self.texts);
            }
            WHISPERS => self.with_ui(text, |ui, around| {
                ui.talk("", around.desktop, around.texts, around.text);
            }),
            // TODO: no chat rooms and no job chat, open their windows here once those are there.
            ROOMS => self.not_here("Chat Room"),
            JOB_CHAT | JOBS => {
                let name = self.texts.get("GAME_JOBCHAT_LOG_TITLE").to_owned();
                self.not_here(&name);
            }
            _ => return,
        }
        self.hud.begin(&mut self.desktop);
    }

    fn tell(&mut self, mode: usize, line: &str) -> Option<Action> {
        if mode == JOB {
            let name = self.texts.get("GAME_JOBCHAT_LOG_TITLE").to_owned();
            self.not_here(&name);
            return None;
        }
        if mode != WHISPER {
            let audience = [Audience::Near, Audience::Party, Audience::Ring][mode.min(2)];
            return map::say(audience, line).map(Action::Send);
        }
        let (to, line) = line.split_once(' ')?;
        self.hud.log(WHISPER_CHAT, &format!("<{to}"), line);
        social::whisper(to, line).map(Action::Login)
    }

    /// A key with Ctrl or Alt, or Insert. Gives nothing if it does not stand for something.
    pub fn short_key(
        &mut self,
        key: &Key,
        control: bool,
        alt: bool,
        tables: &Tables,
        text: &Text,
    ) -> Option<Vec<Action>> {
        if self.state != State::Playing || self.event.busy() {
            return None;
        }
        match key {
            Key::Named(NamedKey::Insert) => Some(vec![Action::Send(social::SIT.to_vec())]),
            Key::Character(c) if control != alt => {
                let line = self.macros.key(alt, c.chars().next()?)?.to_owned();
                Some(self.say(0, &line, tables, text))
            }
            _ => None,
        }
    }

    /// A row of the menu at the bottom that is about other players, or that is not there yet.
    pub(super) fn open_row(&mut self, row: u16, tables: &Tables, text: &Text) {
        let Some(row) = self.open_journey(row, tables) else {
            return;
        };
        if let Some(tab) = social_ui::tab_of(row) {
            let desktop = &mut self.desktop;
            self.company.ui.toggle(tab, desktop, &self.texts);
        } else if row == menu::QUEST {
            self.company.quests.toggle(&mut self.desktop);
        } else if row == menu::STATE_ICONS {
            (self.wars.icons).toggle(&mut self.desktop, &self.texts, text);
        } else if row == menu::WORLD_MAP {
            self.open_world();
        } else if row == menu::ALLOWED {
            self.with_ui(text, |ui, around| ui.allowed_menu(around));
        } else {
            let key = format!("GAME_SHORTCUTMENU_POPUPMENU_{row}");
            let name = self.texts.get(&key).to_owned();
            self.not_here(&name);
        }
    }

    pub(super) fn with_ui<T>(
        &mut self,
        text: &Text,
        f: impl FnOnce(&mut SocialUi, &mut Around) -> T,
    ) -> T {
        let Company { circle, ui, .. } = &mut self.company;
        let (desktop, texts) = (&mut self.desktop, &*self.texts);
        let mut around = Around {
            circle,
            desktop,
            texts,
            text,
        };
        f(ui, &mut around)
    }

    pub(super) fn use_social(
        &mut self,
        command: Command,
        tables: &Tables,
        text: &Text,
    ) -> Vec<Action> {
        if command.0 == LOOK {
            self.desktop.close(LOOK);
            let whom = &self.company.worn.whom;
            let seen = self.others.values().find(|(_, a)| a.name == *whom);
            // By which number it is named is a guess: the one that it was asked for with.
            let person = seen.map(|(_, someone)| someone.person);
            let packet = person.map(|p| Action::Send(social::looked(p)));
            return packet.into_iter().collect();
        }
        let words = &tables.words;
        let deeds = self.with_ui(text, |ui, around| ui.command(command, words, around));
        self.act(deeds, tables, text)
    }

    fn act(&mut self, deeds: Vec<social_ui::Deed>, tables: &Tables, text: &Text) -> Vec<Action> {
        let mut actions = Vec::new();
        for deed in deeds {
            match deed {
                social_ui::Deed::Send(packet) => actions.push(Action::Send(packet)),
                social_ui::Deed::Login(packet) => actions.push(Action::Login(packet)),
                social_ui::Deed::Line(line) => self.notice(line),
                social_ui::Deed::Circle(change) => self.company.circle.apply(change),
                social_ui::Deed::Menu(actor) => self.menu_of(actor, tables, text),
                social_ui::Deed::Possess(row) => actions.extend(self.possess(row, text)),
                social_ui::Deed::Row(row) => {
                    if let Some(row) = self.open_journey(row, tables) {
                        actions.extend(self.open_partner(row, tables, text).into_iter().flatten());
                    }
                }
                social_ui::Deed::OwnShop => {
                    let deed = self.stalls.toggle(&mut self.desktop);
                    actions.extend(self.manage([deed], tables));
                }
                social_ui::Deed::Golem(golem) => {
                    actions.extend(self.visit_golem(golem).into_iter().map(Action::Send));
                }
                social_ui::Deed::Journey(menu @ (garden::MENU | garden::SEATS), row) => {
                    let packets = self.choose_for_piece(menu, row, tables, text);
                    actions.extend(packets.map(Action::Send));
                }
                social_ui::Deed::Journey(menu, row) => self.chosen(menu, row, tables),
                social_ui::Deed::Macro(pick) => self.pick_macro(pick, tables, text),
                social_ui::Deed::Run(line) => actions.extend(self.say(0, &line, tables, text)),
            }
        }
        actions
    }

    /// A menu whose rows come back in [`Self::chosen`].
    pub(super) fn choose_from(&mut self, id: u16, rows: Vec<(String, u32)>, text: &Text) {
        let row = |(name, n)| (name, crate::text::BROWN, social_ui::Choice::Journey(id, n));
        let rows = rows.into_iter().map(row).collect();
        let desktop = &mut self.desktop;
        self.company.ui.open_menu(rows, desktop, text);
    }

    pub(super) fn has_sign(&self) -> bool {
        self.company.balloons.has_sign(self.id)
    }

    fn menu_of(&mut self, actor: u32, tables: &Tables, text: &Text) {
        self.company.circle.bonds.own = (self.me.job, self.me.levels.level);
        self.company.circle.stance = self.stance(actor);
        if actor == self.id {
            let rides = self.rides(tables).then_some(actor);
            // Merchants only.
            let sells = matches!(self.me.job, 0x6F | 0x71 | 0x73 | 0x75);
            let walks = journey::on_map(self.map, tables);
            let has = (self.has_sign(), sells, walks);
            let form = self.other_form();
            self.with_ui(text, |ui, around| ui.own_menu(has, rides, form, around));
        } else if self.pets.knows(actor) {
            self.pet_menu(actor, text);
        } else if let Some((_, someone)) = self.others.get(&actor) {
            let who = (actor, someone.person, someone.name.clone());
            let shop = self.company.shop_of(actor).is_some() && self.may_deal();
            let in_groups = (!someone.party.is_empty(), !someone.ring.is_empty(), shop);
            self.with_ui(text, |ui, around| ui.menu_of(who, in_groups, around));
        }
    }

    /// The next frame, for questions, the right button and what runs out.
    pub(super) fn update_company(&mut self, dt: f32, tables: &Tables, text: &Text) -> Vec<Action> {
        self.company.balloons.update(dt);
        self.company.world.update(dt);
        let mut actions = Vec::new();
        for asked in std::mem::take(&mut self.company.asked) {
            // Who is blocked is refused at once.
            let circle = &mut self.company.circle;
            if circle.bonds.blocks(&asked.name) {
                circle.trading &= asked.what != Request::Trade;
                let packet = social::reply(asked.what, asked.person, false);
                actions.push(match asked.what {
                    Request::Friend => Action::Login(packet),
                    _ => Action::Send(packet),
                });
                continue;
            }
            let (ui, desktop) = (&mut self.company.ui, &mut self.desktop);
            ui.asked(&asked, desktop, &self.texts, text);
        }
        for asked in std::mem::take(&mut self.company.circle.bonds.asked) {
            self.with_ui(text, |ui, around| ui.asked_for_bond(asked, around));
        }
        for (name, line) in std::mem::take(&mut self.company.whispers) {
            // `0x813890`
            if self.with_ui(text, |ui, around| ui.whispered_first(&name, &line, around)) {
                let half = Level {
                    own: 0.5,
                    ..Level::FULL
                };
                actions.push(Action::Heard(WHISPER_SOUND, half));
            } else {
                self.hud.log(WHISPER_CHAT, &name, &line);
            }
        }
        if std::mem::take(&mut self.company.clicked) && !self.event.busy() {
            if let Some(id) = garden_ui::listed(&self.garden.pieces, &mut self.desktop) {
                self.menu_of_piece(id, tables, text);
            } else if self.desktop.covered() {
                self.with_ui(text, |ui, around| ui.right_click(around));
            } else {
                let mut under = self.people_under_mouse();
                under.extend(self.pets_under_mouse());
                match under[..] {
                    [] => {
                        let golem = self.golem_under_mouse();
                        let row = golem.and_then(|id| self.golems.all.get(&id)?.row());
                        if let Some((id, row)) = golem.zip(row) {
                            self.with_ui(text, |ui, around| ui.golem_menu(id, row, around));
                        } else if !self.furniture_menu(tables, text) {
                            self.guide_menu(text);
                        }
                    }
                    [one] => self.menu_of(one, tables, text),
                    ref several => {
                        let name = |id: &u32| match self.others.get(id) {
                            Some((_, someone)) => (*id, someone.name.clone()),
                            None => (*id, self.own.name.clone()),
                        };
                        let names = several.iter().map(name).collect();
                        self.with_ui(text, |ui, around| ui.whom(names, around));
                    }
                }
            }
        }
        let deeds = self.with_ui(text, |ui, around| ui.update(dt, around));
        actions.extend(self.act(deeds, tables, text));
        actions
    }

    /// What is said and written over heads. Under the windows.
    pub(super) fn draw_heads(&mut self, painter: &mut Painter, options: &Options) {
        self.company.shown = options.over_heads();
        self.macros.edits = options.edits();
        let shown = self.company.shown;
        let Some(place) = &self.place else { return };
        let map = &place.land.map;
        let eye = self.camera.eye();
        let own =
            (self.state != State::Appearing).then_some((&self.id, &place.player.walker, &self.own));
        let others = self.others.iter().map(|(id, (w, a))| (id, w, a));
        let mut heads = Vec::new();
        for (&actor, walker, someone) in others.chain(own) {
            // Whoever is too far away has no name either.
            let Some(height) = someone.head() else {
                continue;
            };
            let feet = walker.position(map);
            let at = |place| {
                let at = self.project(feet + place)?;
                Some((at.x as i32, at.y as i32))
            };
            let signs = someone.seat.is_none();
            heads.push(Head {
                actor,
                away: eye.distance(feet),
                name: at(self.mouth(actor, someone, feet, height)),
                sign: signs.then(|| at(Vec3::Y * SIGN_HEIGHT)).flatten(),
                seat: someone.seat.map(|s| s.place),
            });
        }
        heads.sort_by(|a, b| b.away.total_cmp(&a.away));
        let one_only = shown.signs == 1 || shown.shops == 1;
        let lit = one_only.then(|| self.people_under_mouse().first().copied());
        let balloons = &mut self.company.balloons;
        balloons.draw(painter, &heads, shown, lit.flatten());
        self.draw_objects(painter, options);
        self.draw_golems(painter, options.named("GolemShopComment") != 0);
    }

    pub(super) fn draw_banners(&self, painter: &mut Painter) {
        let width = self.desktop.size.0;
        self.company.balloons.draw_banners(painter, width);
    }

    /// Fills the windows just before they are drawn.
    pub(super) fn prepare_company(&mut self, painter: &mut Painter, tables: &Tables) {
        let Some(place) = &self.place else { return };
        let own = &self.me;
        let (job, cell) = (own.job as i32, place.player.walker.cell());
        let wearer = self.wearer();
        let Company {
            circle,
            ui,
            worn,
            tasks,
            quests,
            world,
            search,
            shown,
            ..
        } = &mut self.company;
        circle.mirror(own, job, self.map, cell);
        let me = Person {
            id: circle.me,
            name: own.name.clone(),
            map: self.map,
            job,
            level: own.levels.level,
            job_level: own.job_level(),
            ..Default::default()
        };
        let words = |someone: &Actor| std::array::from_fn(|i| someone.fight.words[i]);
        let seen = |actor: u32| {
            if actor == self.id {
                return Some((
                    own.name.clone(),
                    own.points[0],
                    own.most[0],
                    words(&self.own),
                ));
            }
            let (_, someone) = self.others.get(&actor)?;
            let fight = &someone.fight;
            Some((
                someone.name.clone(),
                fight.points[0],
                fight.most[0],
                words(someone),
            ))
        };
        let (desktop, texts) = (&mut self.desktop, &self.texts);
        let given = (&tables.words, &**texts, &self.loader);
        let all = (tables, &**texts, &self.loader);
        let mut shelf = Shelf {
            bag: &self.bag,
            stock: &mut self.stock,
            tables,
            texts,
            loader: &self.loader,
            wearer,
        };
        worn.prepare(desktop, &mut shelf);
        let stock = &mut self.stock;
        quests.prepare(tasks, me.level, stock, desktop, all, &painter.small);
        let party = circle.members.iter();
        let party = party.filter(|p| p.map == self.map && p.id != circle.me);
        let party = party.map(|p| (p.index, p.name.clone(), p.cell));
        self.hud.marks = world.marks(self.map, party, tables);
        let here = Here {
            map: self.map,
            cell,
            degrees: place.player.walker.degrees(),
        };
        search.prepare(desktop);
        world.prepare(quests.shown(tasks), &here, desktop, all, painter);
        ui.prepare(circle, (&me, shown.party), desktop, given, painter, seen);
    }
}
