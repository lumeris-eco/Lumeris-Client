//! The part of the map screen about dungeons, captures and the fields of the main story.
//!
//! From eco.exe: arriving `0x911850`, whether the map of the world opens `0x787520`.

use super::*;
use crate::depths::{self, Deep, Depths, deep};
use crate::goals::{self, Goals};
use crate::scene::{self, Scene};
use crate::world_map::{Here, WORLD};
pub(super) use eco_protocol::depths::Depths as Told;
use std::time::Instant;

/// Where the reward is, once (`0x647930`).
const REWARDED: u32 = 1805;

#[derive(Default)]
pub struct Deeps {
    maps: Depths,
    goals: Goals,
    pub(super) scene: Scene,
    /// What came with the order to go to a map, until it is there.
    entered: Option<Told>,
    /// Up to when the clocks have run. They also do while a map is loaded.
    clocks: Option<Instant>,
}

impl Deeps {
    pub fn loaded(&mut self, which: &gallery::Picture, picture: &mut Option<Texture>) {
        self.maps.loaded(which, picture);
        self.scene.loaded(which, picture);
    }

    /// What is told now is about the next map. Only its clock runs at once.
    pub fn waits(&self, told: &Told) -> bool {
        let now = matches!(
            told,
            Told::Entered { .. } | Told::Start { .. } | Told::Time(_)
        );
        !now && self.entered.is_some()
    }

    pub fn keeps_music(&self) -> bool {
        self.goals.keeps_music()
    }

    fn pass(&mut self) {
        let now = Instant::now();
        let gone = self.clocks.replace(now).map(|before| now - before);
        self.goals.pass(gone.unwrap_or_default().as_secs_f32());
    }
}

impl Field {
    pub(super) fn hear_depths(&mut self, told: Told, tables: &Tables) -> Vec<Action> {
        self.deeps.pass();
        let Deeps {
            maps,
            goals,
            scene,
            entered,
            ..
        } = &mut self.deeps;
        let book = &tables.depths;
        let (mut effects, mut actions) = (Vec::new(), Vec::new());
        match told {
            Told::Entered { .. } => *entered = Some(told),
            Told::Member {
                person,
                map,
                grid,
                turned,
            } => {
                maps.see(map, grid, turned, book);
                maps.member(person, grid);
            }
            Told::Forgotten => maps.forget(),
            Told::Start {
                story,
                capture,
                seconds,
            } => goals.start(story, capture, seconds),
            Told::Floor(all) => {
                maps.no_rooms();
                effects = goals.floor(all, &book.goals, &self.texts);
            }
            Told::Room {
                page,
                map,
                music,
                goals: all,
                events,
            } => {
                maps.room(page, map, book);
                effects = goals.room([all, events], &book.goals, &self.texts);
                if music > 0 && !goals.hurried() {
                    actions.push(Action::Music(music));
                }
            }
            Told::Time(seconds) => goals.time(seconds),
            Told::Goal { story, list, goal } => {
                let moment = goals.goal(story, list, goal, &book.goals, &self.texts);
                if let Some(line) = moment.banner {
                    self.company.announce(0, &line);
                }
                effects = moment.effects;
            }
            Told::End(seconds) => {
                let (map, music) = goals.end(seconds, &book.goals);
                maps.reward(map, book);
                actions.push(Action::Music(music));
            }
            Told::Mark { mark, .. } => {
                if let Some(line) = goals.mark(mark, &book.goals) {
                    self.company.announce(0, &line);
                }
            }
            Told::Talk { story, id } => scene.hear((story, id), &book.scenes),
        }
        for (cell, effect) in effects {
            let start = Start::on_cell(effect, cell, GENERAL);
            self.shows.effects.start(start);
        }
        actions
    }

    /// Another map is there.
    pub(super) fn arrive_depths(&mut self, tables: &Tables) {
        self.deeps.pass();
        let (mut piece, mut way, mut direction) = (None, 4, None);
        if let Some(Told::Entered {
            map,
            turned,
            grid,
            look,
        }) = self.deeps.entered.take()
            && map == self.map
        {
            (piece, way, direction) = (grid, turned, look);
        }
        self.deeps.maps.enter(self.map, piece, way, &tables.depths);
        // At once: a window without a map goes out of sight and stays there.
        let shown = deep(self.map) == Some(Deep::Dungeon) && tables.depths.drawn(self.map);
        self.hud.dungeon = shown.then(|| (Vec::new(), self.deeps.maps.north()));
        self.camera
            .set_north((depths::north(way) as f32).to_radians());
        if let Some(direction) = direction {
            let yaw = f32::from(direction) * 45.0;
            self.camera.turn_to(yaw.to_radians());
        }
        let window = self.desktop.window(WORLD);
        // The window has other things in it for each kind. That it closes is a guess.
        if window.is_some_and(|w| {
            w.controls
                .iter()
                .any(|c| matches!(c.kind, crate::ui::Kind::Tab { .. }))
        }) == deep(self.map).is_some()
        {
            self.desktop.close(WORLD);
        }
        // `0x791a50`
        let window = match self.map / 10_000_000 {
            8 => Some(goals::ARK),
            12 => Some(goals::STORY),
            _ => None,
        };
        self.deeps.goals.arrive(window, &mut self.desktop);
        if window == Some(goals::ARK) && self.deeps.goals.take_reward() {
            let start = Start::on(REWARDED, self.id, GENERAL);
            self.shows.effects.start(start);
        }
    }

    pub(super) fn update_depths(&mut self, dt: f32, tables: &Tables, text: &Text) -> Vec<Action> {
        let mut actions = Vec::new();
        self.deeps.pass();
        let Deeps { goals, scene, .. } = &mut self.deeps;
        actions.extend(goals.music(&tables.depths.goals).map(Action::Music));
        let name = &self.me.name;
        if let Some(said) = scene.update(dt, &tables.depths.scenes, name, text) {
            if said.first {
                let level = Level {
                    own: 0.5,
                    ..Level::FULL
                };
                actions.push(Action::Heard(scene::BEGINS, level));
            }
            actions.extend(said.voice.map(Action::Voice));
            self.hud.log(scene::CHANNEL, &said.name, &said.text);
        }
        actions
    }

    /// Whether it was a button of these windows.
    pub(super) fn use_depths(&mut self, (window, control): (u16, u16), tables: &Tables) -> bool {
        if window == scene::WINDOW {
            self.deeps.scene.command(control);
            return true;
        }
        let owns = goals::WINDOWS.contains(&window);
        if owns {
            let (goals, book) = (&mut self.deeps.goals, &tables.depths.goals);
            goals.command(window, control, &mut self.desktop, book);
        }
        owns
    }

    pub(super) fn can_open_world(&self) -> bool {
        self.hud
            .map_size()
            .is_some_and(|size| deep(self.map) != Some(Deep::Capture) || depths::is_room(size))
    }

    /// After the party is known.
    pub(super) fn prepare_depths(&mut self, painter: &mut Painter, tables: &Tables) {
        let Some(place) = &self.place else { return };
        let kind = deep(self.map);
        let maps = &mut self.deeps.maps;
        maps.upload(painter);
        let members = self.company.circle.members.iter();
        let party: Vec<_> = members.map(|p| (p.id, p.name.clone(), p.map)).collect();
        let near = maps.near(&party, &self.loader);
        if let Some(kind) = kind {
            let here = Here {
                map: self.map,
                cell: place.player.walker.cell(),
                degrees: place.player.walker.degrees(),
            };
            maps.draw_world(kind, &near, &here, &mut self.desktop, &self.loader);
        }
        let (desktop, texts) = (&mut self.desktop, &self.texts);
        let Deeps { goals, scene, .. } = &mut self.deeps;
        goals.prepare(desktop, &tables.depths.goals, texts, painter);
        scene.prepare(desktop, texts, &self.loader, painter);
        let at = |actor: u32| {
            let (walker, _) = self.others.get(&actor)?;
            Some(walker.cell())
        };
        self.hud.marks[0].extend(self.deeps.goals.marks(tables, at));
        let Deeps { maps, goals, .. } = &mut self.deeps;
        let (cells, seconds) = goals.places();
        self.hud.light(cells, seconds, &self.loader);
        let north = maps.north();
        if let Some(dungeon) = &mut self.hud.dungeon {
            *dungeon = (near, north);
        }
    }
}
