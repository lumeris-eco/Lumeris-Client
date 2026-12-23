//! Missions: the list to choose one from, and the window about the one that is on.
//!
//! From eco.exe: packets `0x85df40`, `0x85e0c0`, `0x85e170` and `0x85e210`, percent `0x95e8d0`, list `0x7a9370`, `0x7aa4d0`, `0x7aea70`,
//! `0x7abbf0` and `0x7af1b0`, window `0x7a99a0`, `0x7aeca0` and `0x7ac490`, its text `0x7ade40`, where it is on the map of the world `0x7899a0`.

use crate::bag::Bag;
use crate::info::Texts;
use crate::journey::Deed;
use crate::look::{Tables, cell, number};
use crate::quests::{PERSON, PLACE, fill, rich};
use crate::text::{BROWN, DARK_BROWN, Text};
use crate::ui::{
    Art, At, CANCEL, CLOSE, Command, Control, Desktop, Font, Kind, List, OK, Painter, Sheet,
    Sprite, Window, text,
};
use eco_assets::archive::Archive;
use eco_assets::table::parse_table;
use eco_protocol::quest::{DONE, FAILED, NONE, Quest, RUNNING, take_mission};
use std::collections::HashMap;
use std::io::Result;
use std::ops::RangeInclusive;

const LIST_WINDOW: u16 = 0x28A0;
const MISSION: u16 = 0x104;
pub const WINDOWS: [u16; 2] = [LIST_WINDOW, MISSION];

const WORLD: u16 = 0xF1;
const DETAILS: u16 = 0x28A3;
const LIST: u16 = 0x110;

/// "Mission Ticket". Lumeris leaves out which item pays.
const TICKET: u32 = 10_056_800;
/// The places of an item that count: the body and the three bags.
const BAGS: RangeInclusive<u8> = 2..=5;
const WHITE: u32 = 0xFFFF_FFFF;
const GREY: u32 = 0xFF50_5050;

struct Mission {
    title: String,
    minutes: u32,
    map: u32,
    count: u32,
    client: u32,
    report: u32,
    subtitle: String,
    text: String,
}

struct Step {
    title: String,
    percent: u32,
    /// Monsters to defeat, else NPCs to talk to.
    hunt: bool,
    /// 0 for the floors that have no number of their own.
    map: u32,
    /// Monster and how many, or NPC and what to do there.
    things: [(u32, u32); 3],
}

/// The tables.
#[derive(Default)]
pub struct Ledger {
    missions: HashMap<u32, Mission>,
    steps: HashMap<(u32, u32), Step>,
}

impl Ledger {
    pub fn open(archive: &mut Archive) -> Result<Self> {
        let mut table = |name: &str| {
            let bytes = archive.read(name)?.unwrap_or_default();
            Ok::<_, std::io::Error>(parse_table(&bytes))
        };
        let text = |r: &[String], i| cell(r, i).replace("$R", "\n").replace("$r", "\n");
        let missions = table("mission_info.csv")?;
        let missions = missions.iter().map(|r| {
            let mission = Mission {
                title: text(r, 1),
                minutes: number(r, 2),
                map: number(r, 3),
                count: number(r, 4),
                client: number(r, 5),
                report: number(r, 6),
                subtitle: text(r, 7),
                text: text(r, 8),
            };
            (number(r, 0), mission)
        });
        let steps = table("mission_instructions.csv")?;
        let steps = steps.iter().map(|r| {
            let step = Step {
                title: text(r, 2),
                percent: number(r, 3),
                hunt: number(r, 4) == 1,
                map: number(r, 5),
                things: [6, 8, 10].map(|i| (number(r, i), number(r, i + 1))),
            };
            ((number(r, 0), number(r, 1)), step)
        });
        Ok(Self {
            missions: missions.collect(),
            steps: steps.collect(),
        })
    }
}

#[derive(Default)]
pub struct Missions {
    id: u32,
    state: u8,
    step: u32,
    progress: Vec<u32>,
    /// Until it fails.
    seconds: f32,
    /// What pays for one, and what there is to choose from.
    item: u32,
    offers: Vec<u32>,
    /// The one of the list that the window is about. The original writes it over the mission itself.
    preview: Option<u32>,
    /// A window to open in the next frame.
    opens: Option<u16>,
}

fn carried(bag: &Bag, item: u32) -> u32 {
    let there = bag.items.iter();
    let there = there.filter(|i| i.kind == item && BAGS.contains(&i.place));
    there.map(|i| u32::from(i.count)).sum()
}

fn person(npc: u32, tables: &Tables) -> Option<&crate::look::Npc> {
    tables.npcs.iter().find(|n| n.id == npc)
}

/// The gauge that missions and events share: `backs` below its light or above it.
pub fn gauge(art: &mut Vec<Art>, (x, y): (i32, i32), percent: u32, backs_first: bool, sign: i32) {
    let part = |u, v, w, h| Sprite(Sheet::Part28, [u, v, w, h]);
    let backs = |art: &mut Vec<Art>| {
        art.push(Art::Sprite(part(126, 34, 130, 20), (x - 2, y - 2)));
        art.push(Art::Sprite(part(127, 54, 129, 20), (x + 128, y - 2)));
    };
    if backs_first {
        backs(art);
    }
    match percent.min(100) {
        0 => {}
        100 => art.push(Art::Sprite(part(0, 17, 256, 17), (x, y))),
        n => {
            let to = [x, y, x + (256 * n / 100) as i32, y + 17];
            art.push(Art::Stretch(part(0, 0, 256, 17), to));
        }
    }
    if !backs_first {
        backs(art);
    }
    // `0x7a2150`: the last digit is 24 pixels to the right.
    for (i, digit) in percent.to_string().bytes().rev().take(3).enumerate() {
        let u = [87, 15, 23, 31, 39, 47, 55, 63, 71, 79][usize::from(digit - b'0')];
        let at = (x + 210 + 24 - 8 * i as i32, y);
        art.push(Art::Sprite(part(u, 35, 8, 16), at));
    }
    art.push(Art::Sprite(part(95, 35, 8, 16), (x + sign, y)));
}

impl Missions {
    /// Gives back what is not about missions.
    pub fn hear(&mut self, news: Quest) -> Option<Quest> {
        match news {
            Quest::Missions(item, offers) => {
                self.item = if item == 0 { TICKET } else { item };
                (self.offers, self.preview) = (offers, None);
                self.opens = Some(LIST_WINDOW);
            }
            Quest::CloseMissions => self.offers.clear(),
            Quest::Mission {
                id,
                step,
                state,
                progress,
                seconds,
            } => {
                (self.id, self.step, self.state) = (id, step, state);
                (self.progress, self.seconds) = (progress, seconds as f32);
            }
            Quest::MissionStep { id, step, progress } => {
                (self.id, self.step, self.progress) = (id, step, progress);
            }
            Quest::MissionState(_, NONE) => (self.id, self.state) = (0, NONE),
            Quest::MissionState(id, state) => (self.id, self.state) = (id, state),
            other => return Some(other),
        }
        None
    }

    pub fn update(&mut self, dt: f32) {
        self.seconds -= dt;
        // The client says so itself (`0x7ac490`), but only when it sees exactly 0.
        if self.state == RUNNING && self.seconds <= 0.0 {
            self.state = FAILED;
        }
    }

    pub fn toggle(&mut self, desktop: &mut Desktop) {
        match desktop.window(MISSION).is_some() {
            true => desktop.close(MISSION),
            false => self.opens = Some(MISSION),
        }
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        bag: &Bag,
        ledger: &Ledger,
    ) -> Vec<Deed> {
        if window == MISSION {
            match control {
                WORLD => return vec![Deed::World],
                CLOSE => desktop.close(MISSION),
                _ => {}
            }
            return Vec::new();
        }
        let chosen = self.chosen(desktop);
        let mission = chosen.and_then(|id| ledger.missions.get(&id));
        let enough = mission.is_some_and(|m| carried(bag, self.item) >= m.count);
        let answer = match control {
            DETAILS => {
                self.preview = chosen;
                self.opens = Some(MISSION);
                return Vec::new();
            }
            OK if enough => chosen,
            // Two clicks on one that costs too much.
            OK if !self.offers.is_empty() => return Vec::new(),
            OK | CANCEL => None,
            _ => return Vec::new(),
        };
        // The original waits for the server to close it, which Lumeris never does.
        self.offers.clear();
        let error =
            (control == OK && answer.is_none()).then_some(Deed::Line("GAME_MISSIONLISTWND_OKERR"));
        let sent = Deed::Send(take_mission(answer));
        error.into_iter().chain([sent]).collect()
    }

    fn chosen(&self, desktop: &mut Desktop) -> Option<u32> {
        match &desktop.window(LIST_WINDOW)?.control(LIST)?.kind {
            Kind::List(list) => self.offers.get(list.selected).copied(),
            _ => None,
        }
    }

    /// The map that matters now, for the map of the world.
    pub fn target(&self, tables: &Tables) -> Option<u32> {
        let ledger = &tables.lore.missions;
        let mission = ledger.missions.get(&self.preview.unwrap_or(self.id))?;
        let home = |npc| person(npc, tables).map(|n| n.map);
        let map = match self.state {
            _ if self.preview.is_some() => Some(mission.map),
            RUNNING => ledger.steps.get(&(self.id, self.step)).map(|s| s.map),
            DONE if mission.report > 0 => home(mission.report),
            DONE | FAILED => home(mission.client),
            _ => None,
        };
        map.filter(|&map| map > 0)
    }

    fn open(&self, id: u16, desktop: &mut Desktop, texts: &Texts) {
        let mut window = Window {
            id,
            at: (400, 250),
            size: (335, 247),
            title: Some(texts.get("GAME_MISSION_TITLE").to_owned()),
            icon: true,
            badge: Some((200, 80)),
            ..Default::default()
        };
        if id == LIST_WINDOW {
            let button = |id, x, u| Control::button(id, [x, 242, 56, 16], Sheet::Buttons, (u, 0));
            let (width, height) = desktop.size;
            window = Window {
                id,
                at: ((width - 297) / 2, (height - 264) / 2),
                size: (297, 264),
                plain: true,
                title: Some(texts.get("GAME_MISSIONLISTWND_TITLE").to_owned()),
                // TODO: without the scroll bar, which needs more than the six rows that a giver has.
                controls: vec![
                    Control {
                        id: LIST,
                        rect: [10, 71, 274, 237],
                        kind: Kind::List(List::new(Vec::new(), usize::MAX)),
                    },
                    Control::button(DETAILS, [186, 26, 103, 18], Sheet::MapButtons, (94, 0)),
                    button(OK, 154, 0),
                    button(CANCEL, 214, 56),
                ],
                ..Default::default()
            };
            window.focus_on(LIST);
        }
        desktop.open(window);
    }

    /// Fills the windows that are open.
    pub fn prepare(
        &mut self,
        bag: &Bag,
        desktop: &mut Desktop,
        tables: &Tables,
        texts: &Texts,
        painter: &Painter,
    ) {
        if let Some(id) = self.opens.take() {
            match id == MISSION && desktop.window(id).is_some() {
                true => desktop.activate(id),
                false => self.open(id, desktop, texts),
            }
        }
        if self.offers.is_empty() && desktop.window(LIST_WINDOW).is_some() {
            desktop.close(LIST_WINDOW);
            self.preview = None;
        }
        let chosen = self.chosen(desktop);
        if let Some(window) = desktop.window(LIST_WINDOW) {
            self.prepare_list(window, chosen, bag, tables, texts, painter);
        }
        if let Some(window) = desktop.window(MISSION) {
            self.prepare_mission(window, tables, texts, painter);
        }
    }

    fn prepare_list(
        &self,
        window: &mut Window,
        chosen: Option<u32>,
        bag: &Bag,
        tables: &Tables,
        texts: &Texts,
        painter: &Painter,
    ) {
        let missions = &tables.lore.missions.missions;
        let there = carried(bag, self.item);
        if let Some(Kind::List(list)) = window.control(LIST).map(|c| &mut c.kind) {
            let rows = self.offers.iter().map(|id| missions.get(id));
            let row = |m: Option<&Mission>| match m {
                Some(m) if there >= m.count => (m.title.clone(), WHITE),
                Some(m) => (m.title.clone(), GREY),
                None => (String::new(), GREY),
            };
            (list.rows, list.colors) = rows.map(row).unzip();
        }
        let mission = chosen.and_then(|id| missions.get(&id));
        window.enable(DETAILS, mission.is_some());
        window.enable(OK, mission.is_some_and(|m| there >= m.count));
        window.art.clear();
        // `0x7aa4d0`
        let mut put = |place, line: &str, at| {
            let art = text(painter, place, Font::Usual, line, BROWN, at);
            window.art.push(art);
        };
        let item = tables.items.get(&self.item).map_or("", |i| &i.name);
        put([4, 23, 126, 14], item, At::Left);
        let limit = texts.get("GAME_QUEST_TITLE_LIMIT");
        put([4, 44, 56, 14], limit, At::Left);
        if let Some(mission) = mission {
            let numbers = [
                (23, "GAME_MISSIONLISTWND_ITEMNUMTEXT", mission.count),
                (44, "GAME_QUEST_LIMIT_TIME", mission.minutes),
            ];
            for (y, key, n) in numbers {
                let line = fill(texts.get(key), &[&n.to_string()]);
                put([143, y, 35, 14], &line, At::Right);
            }
        }
    }

    fn prepare_mission(
        &self,
        window: &mut Window,
        tables: &Tables,
        texts: &Texts,
        painter: &Painter,
    ) {
        let small = &painter.small;
        let ledger = &tables.lore.missions;
        let id = self.preview.unwrap_or(self.id);
        let mission = ledger.missions.get(&id);
        let step = ledger.steps.get(&(id, self.step));
        let button = Control::button(WORLD, [235, 44, 94, 18], Sheet::MapButtons, (0, 0));
        window.controls = vec![button.when(mission.is_some()), crate::stock::cross(335)];
        let mut art = vec![
            Art::Sprite(Sprite(Sheet::Labels, [0, 216, 96, 12]), (8, 43)),
            Art::Sprite(Sprite(Sheet::Labels, [96, 216, 96, 12]), (8, 61)),
            Art::Field([8, 93, 327, 222]),
        ];
        let put = |art: &mut Vec<Art>, at, text: &str, color| {
            art.push(Art::Text(Font::Small, at, text.to_owned(), color, false));
        };
        put(
            &mut art,
            (8, 79),
            texts.get("GAME_QUEST_MISSION_TARGET"),
            DARK_BROWN,
        );
        put(
            &mut art,
            (12, 228),
            texts.get("GAME_QUEST_MISSION_GAUGE"),
            DARK_BROWN,
        );
        let mut percent = 0;
        let state = self.state;
        if let Some(mission) = mission {
            let counter = texts.get("GAME_QUEST_MISSION_REQUEST_TEMP");
            let name = |npc| person(npc, tables).map_or(counter, |n| &n.name);
            let looks_ahead = self.preview.is_some();
            let title = match step {
                Some(step) if !looks_ahead && state != DONE => &step.title,
                _ => &mission.subtitle,
            };
            // `0x7a99a0`: only the first of its texts stays in the middle.
            let place = [6, 22, 335 - 12, 18];
            art.push(text(painter, place, Font::Small, title, BROWN, At::Middle));
            let minutes = |n: u32| fill(texts.get("GAME_QUEST_LIMIT_TIME"), &[&n.to_string()]);
            if looks_ahead {
                put(&mut art, (73, 60), &minutes(mission.minutes), BROWN);
                rich(&mut art, small, (10, 95), &mission.text, &[]);
            } else {
                put(&mut art, (73, 43), name(mission.client), BROWN);
                let label = match state {
                    RUNNING => ("WORKING", 0xFFFF_6600),
                    DONE => ("SUCCES", 0xFF00_0099),
                    _ => ("FAILED", 0xFFFF_0033),
                };
                let text = texts.get(&format!("GAME_QUEST_MISSION_STATE_{}", label.0));
                put(&mut art, (140, 79), text, label.1);
                if state == RUNNING {
                    let left = (self.seconds / 60.0).ceil().max(0.0) as u32;
                    put(&mut art, (73, 60), &minutes(left), BROWN);
                    percent = (0..self.step)
                        .filter_map(|n| ledger.steps.get(&(id, n)))
                        .map(|s| s.percent)
                        .sum();
                    if let Some(step) = step {
                        self.work(step, &mut art, tables, texts, small);
                    }
                } else {
                    percent = if state == DONE { 100 } else { 0 };
                    // Only one that has a client reports to somebody else.
                    let to = match mission.report {
                        npc if npc > 0 && mission.client > 0 => name(npc),
                        _ if state == FAILED => name(mission.client),
                        _ => counter,
                    };
                    let text = texts.get("GAME_QUEST_MISSION_SUCCES_TEXT");
                    rich(&mut art, small, (10, 95), text, &[("NPC", to, PERSON)]);
                }
            }
        }
        gauge(&mut art, (70, 226), percent, true, 245);
        window.art = art;
    }

    /// `0x7ade40`
    fn work(&self, step: &Step, art: &mut Vec<Art>, tables: &Tables, texts: &Texts, small: &Text) {
        let place = texts.map(step.map);
        let progress = |i: usize| self.progress.get(i).copied().unwrap_or(0);
        let things = step.things.iter().enumerate();
        let things = things.filter(|(_, (thing, _))| *thing != 0);
        if step.hunt {
            let left = things.filter(|&(i, (_, need))| progress(i) < *need);
            let left = left.map(|(i, (kind, need))| {
                let name = tables.monsters.get(kind).map_or("", |m| &m.name);
                let left = (need - progress(i)).to_string();
                fill(
                    texts.get("GAME_QUEST_MISSION_SUBJUGATE_COND"),
                    &[name, &left],
                )
            });
            let enemies = left.collect::<Vec<_>>().join("\n");
            let values = [("PLACE", &*place, PLACE), ("ENEMY", &*enemies, PERSON)];
            let text = match place.is_empty() {
                true => texts.get("GAME_QUEST_SUBJUGATE"),
                false => texts.get("GAME_QUEST_MISSION_SUBJUGATE_PLACE"),
            };
            rich(art, small, (10, 95), text, &values);
            return;
        }
        let mut values = vec![("PLACE", place.clone(), PLACE)];
        let names = [("NPC0", "MSG0"), ("NPC1", "MSG1"), ("NPC2", "MSG2")];
        values.extend(names.iter().flat_map(|(npc, word)| {
            [(*npc, String::new(), PERSON), (*word, String::new(), WHITE)]
        }));
        for (i, (npc, word)) in things.filter(|&(i, _)| progress(i) < 1) {
            let name = person(*npc, tables).map_or(String::new(), |n| n.name.clone());
            let word = texts.get(&format!("GAME_QUEST_MISSION_NPC{word}"));
            values[1 + 2 * i].1 = name;
            values[2 + 2 * i].1 = word.to_owned();
        }
        let values: Vec<_> = values.iter().map(|(n, v, c)| (*n, &**v, *c)).collect();
        let text = match place.is_empty() {
            true => texts.get("GAME_QUEST_MISSION_NPC"),
            false => texts.get("GAME_QUEST_MISSION_NPC_PLACE"),
        };
        rich(art, small, (10, 95), text, &values);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn texts(window: &Window) -> Vec<&str> {
        let texts = window.art.iter().filter_map(|art| match art {
            Art::Text(_, _, text, ..) => Some(text.as_str()),
            _ => None,
        });
        texts.collect()
    }

    #[test]
    fn a_mission_is_chosen_and_shown() {
        let data = Path::new("../../data");
        let (tables, words) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let mut wardrobe = crate::character::Wardrobe::open(data).unwrap();
        let renderer = crate::viewer::tests::renderer(&mut wardrobe);
        let painter = Painter::open(&renderer, data).unwrap();
        let ledger = &tables.lore.missions;
        let (mut missions, mut desktop) = (Missions::default(), Desktop::default());
        desktop.resize((1024, 768));
        let mut bag = Bag::default();
        let item = |count| eco_protocol::item::Item {
            kind: TICKET,
            count,
            place: 2,
            ..Default::default()
        };
        bag.items.push(item(5));
        let draw = |missions: &mut Missions, bag: &Bag, desktop: &mut Desktop| {
            missions.prepare(bag, desktop, &tables, &words, &painter);
        };
        assert!(missions.hear(Quest::Missions(0, vec![1, 7])).is_none());
        draw(&mut missions, &bag, &mut desktop);
        let ok = (LIST_WINDOW, OK);
        // Nothing is chosen.
        let sent = missions.command(ok, &mut desktop, &bag, ledger);
        assert_eq!(sent, []);
        if let Kind::List(list) = &mut desktop
            .window(LIST_WINDOW)
            .unwrap()
            .control(LIST)
            .unwrap()
            .kind
        {
            assert_eq!(list.colors, [GREY, WHITE]);
            list.selected = 0;
        }
        // It costs 6.
        assert_eq!(missions.command(ok, &mut desktop, &bag, ledger), []);
        bag.items.push(item(1));
        let sent = missions.command(ok, &mut desktop, &bag, ledger);
        assert_eq!(sent, [Deed::Send(take_mission(Some(1)))]);
        draw(&mut missions, &bag, &mut desktop);
        assert!(desktop.window(LIST_WINDOW).is_none());

        missions.hear(Quest::Mission {
            id: 1,
            step: 0,
            state: RUNNING,
            progress: vec![2, 0, 10],
            seconds: 7200,
        });
        missions.toggle(&mut desktop);
        draw(&mut missions, &bag, &mut desktop);
        let window = desktop.window(MISSION).unwrap();
        let all = texts(window).join("|");
        let monster = &tables.monsters[&15_140_100].name;
        assert!(all.contains("120 min"), "{all}");
        assert!(all.contains(&format!("{monster} 8 units")), "{all}");
        assert!(!all.contains(&tables.monsters[&15_190_201].name));
        assert_eq!(missions.target(&tables), Some(20_214_007));
        // The second step begins with the percent of the first.
        missions.hear(Quest::MissionStep {
            id: 1,
            step: 1,
            progress: vec![1, 0, 0],
        });
        draw(&mut missions, &bag, &mut desktop);
        let window = desktop.window(MISSION).unwrap();
        let fifth = |art: &Art| matches!(art, Art::Stretch(_, [70, 226, 121, 243]));
        assert!(window.art.iter().any(fifth));
        missions.update(7201.0);
        assert_eq!(missions.state, FAILED);
        missions.hear(Quest::MissionState(1, NONE));
        assert_eq!(missions.target(&tables), None);
    }
}
