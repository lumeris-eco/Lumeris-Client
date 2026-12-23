//! The part of the map screen that is about the map itself: sky and weather, machines, and what weapons and clothes show.
//!
//! From eco.exe: trails of a motion `0x9008d0`, the effect of clothes `0x9028f0`, what is hidden `0x8f1c30`.

use super::combat::{find, someone};
use super::*;
use crate::boards::{Boards, Moment};
use crate::effect::MOTION;
use crate::fight::State as Doing;
use crate::hud;
use crate::status_ui;
use crate::trains::Trains;
use eco_protocol::world::{self as wire, World as Told};
use std::collections::HashMap;

/// Of whom has come among the best.
const CHAMPION: u32 = 9942;
/// Around whom has a big stamp.
const STAMPED: u32 = 7731;

#[derive(Default)]
pub struct Things {
    pub trains: Trains,
    /// Who cannot be seen, until a script ends.
    mask: u32,
    in_script: bool,
    pub boards: Boards,
}

/// The pictures of what somebody wears, or of a creature.
fn pictures(actor: &Actor) -> &[u32] {
    match &actor.body {
        Some(Body::Person(_, outfit)) => &outfit.pictures[..outfit.pictures.len().min(14)],
        Some(Body::Creature(pict)) => std::slice::from_ref(pict),
        Some(Body::Thing(_)) | None => &[],
    }
}

/// What goes on around whoever wears these: the place for effects alone decides if something is in it, or else what was
/// put on last (`0x9028f0`).
fn glow(pictures: &[u32], glows: &HashMap<u32, [u32; 2]>) -> u32 {
    let own = |pict: &u32| glows.get(pict).map_or(0, |[glow, _]| *glow);
    match pictures.get(13) {
        Some(pict) if *pict > 0 => own(pict),
        _ => pictures
            .iter()
            .rev()
            .map(own)
            .find(|&glow| glow > 0)
            .unwrap_or(0),
    }
}

/// The bit of somebody in the mask of 0x0615; that of the own character is 1.
pub fn kind(actor: &Actor, own: bool, golem: bool) -> u32 {
    match actor.kind {
        _ if golem => 0x40,
        Kind::Pet if own => 2,
        Kind::Player => 4,
        Kind::Pet => 8,
        Kind::Monster { .. } => 0x10,
        Kind::Npc | Kind::Furniture => 0x20,
    }
}

impl Things {
    /// Another map.
    pub fn leave(&mut self) {
        (self.trains, self.mask) = Default::default();
        self.boards.leave();
    }

    /// How far somebody is seen who is seen up to `range`. `bit`: see [`kind`].
    pub fn range(&self, bit: u32, range: i32) -> i32 {
        if self.mask & bit == 0 { range } else { -1 }
    }
}

impl Field {
    pub(super) fn hear_world(&mut self, told: Told, tables: &Tables) -> Vec<Action> {
        match told {
            // Taken when it comes, not when the map is there.
            Told::Clock(_) => {}
            Told::Weather(number) => self.loader.air(self.map, false, number),
            Told::Sky(number) => self.loader.air(self.map, true, number),
            Told::Mask { what, bits, .. } => {
                self.things.mask = Told::mask(self.things.mask, what, bits);
            }
            Told::Window { on, kind, at, .. } => return self.show_window(on, kind, at),
            Told::Ranks(ranks) => {
                let boards = &mut self.things.boards;
                boards.open_ranks(ranks, &mut self.desktop, &self.texts);
            }
            Told::Ranked { actor, rank } if actor == self.id => {
                let (lines, best) = self.things.boards.ranked(rank, &self.texts);
                for line in lines.into_iter().filter(|line| !line.is_empty()) {
                    self.notice(line);
                }
                if best {
                    self.shows
                        .effects
                        .start(Start::on(CHAMPION, self.id, GENERAL));
                }
            }
            Told::Stamps { page, rows } => self.things.boards.have(page, &rows),
            Told::Stamped { page, row, column } => {
                let boards = &mut self.things.boards;
                if boards.stamped(page, row, column) {
                    return self.show_window(true, 0x14, [-1; 2]);
                }
            }
            Told::GardenPart { item, place, color } => {
                return self.build(item, place, color, tables);
            }
            told => self.world(told, tables),
        }
        Vec::new()
    }

    /// A script opens or closes a window (`0x858380`).
    /// TODO: friends, mail, advertisements, the note and what the port has not are left out, as this server never names them; add them when one does.
    pub(super) fn show_window(&mut self, on: bool, kind: u32, at: [i32; 2]) -> Vec<Action> {
        // Farther away no window can be, and sums with it stay small.
        let at = at.map(|v| v.min(i16::MAX.into()));
        let (desktop, texts) = (&mut self.desktop, &*self.texts);
        let boards = &mut self.things.boards;
        let id = match kind {
            1 => status_ui::STATUS,
            2 => stock::ITEMS,
            3 => stock::EQUIPMENT,
            4 => skills::WINDOW,
            7 => quests::TASK,
            8 => hud::MINI_MAP,
            9 => macros::WINDOW,
            // The login server knows it, and the window opens with its answer.
            0x17 if on => {
                boards.put_ranks(at);
                return vec![Action::Login(wire::ASK_RANKS.to_vec())];
            }
            0x14 | 0x15 | 0x17 if !on => {
                boards.close(kind, desktop);
                return Vec::new();
            }
            0x14 => {
                let opens = boards.open_stamps(desktop, texts);
                return opens.then_some(Action::Sound(2554)).into_iter().collect();
            }
            0x15 => {
                boards.open_airship(desktop, texts);
                return Vec::new();
            }
            _ => return Vec::new(),
        };
        let open = desktop.window(id).is_some_and(|w| !w.hidden);
        if open != on {
            match kind {
                1 => self.status.toggle(desktop, texts),
                2 | 3 => self.stock.toggle(id, desktop, texts),
                4 => self.book.toggle(desktop, texts),
                7 => self.company.quests.toggle(desktop),
                9 => self.macros.toggle(desktop, texts),
                _ => {
                    self.hud.toggle_map(desktop);
                }
            }
        }
        if let Some(window) = desktop.window(id).filter(|_| on) {
            let [x, y] = at;
            window.at = (
                if x >= 0 { x } else { window.at.0 },
                if y >= 0 { y } else { window.at.1 },
            );
            desktop.show(id);
        }
        // To where the status is now; closing takes nothing along, unlike the menu does (`0x7e8f20`, `0x7e8470`).
        if on && kind == 1 && !open {
            self.bring_equipment();
        }
        Vec::new()
    }

    /// What everyone's clips have flung since the last frame, which is before what they strike.
    pub(super) fn fling(&mut self, tables: &Tables) {
        let ids: Vec<u32> = self.others.keys().copied().chain([self.id]).collect();
        for id in ids {
            let Some((_, actor)) = someone!(self, id) else {
                continue;
            };
            let times = std::mem::take(&mut actor.fight.flings);
            if times == 0 || !actor.visible() || actor.apart() || actor.fight.unseen() {
                continue;
            }
            let starts: Vec<(u32, u32)> = if actor.fight.state == Doing::Uses {
                let work = actor.fight.works.front();
                let known = work.and_then(|w| Some((w, self.skills.get(&w.skill)?.effects[8])));
                let known = known.filter(|&(_, effect)| effect > 0);
                let each = |(work, effect): (&fight::Work, u32)| {
                    work.hits.iter().map(|h| (effect, h.target)).collect()
                };
                known.map(each).unwrap_or_default()
            } else if let Some(victim) = actor.fight.victim {
                let marks = pictures(actor).iter().filter_map(|p| tables.glows.get(p));
                let marks = marks.map(|[_, mark]| *mark).filter(|&mark| mark > 0);
                marks.map(|mark| (mark, victim)).collect()
            } else {
                Vec::new()
            };
            for _ in 0..times {
                for &(effect, target) in &starts {
                    if self.stands_at(target).is_some() {
                        let start = Start::between(effect, id, target, MOTION);
                        self.shows.effects.start(start);
                    }
                }
            }
        }
    }

    /// Every frame, once everyone is where they are.
    pub(super) fn update_world(&mut self, dt: f32, tables: &Tables) -> Vec<Action> {
        let in_script = self.event.busy();
        if self.things.in_script && !in_script {
            self.things.mask = 0;
        }
        self.things.in_script = in_script;
        let others = self.others.iter_mut().map(|(id, (_, actor))| (*id, actor));
        for (id, actor) in others.chain([(self.id, &mut self.own)]) {
            if actor.built() {
                actor.fight.tints.update(dt);
                let glow = match actor.fight.unseen() || actor.unseen {
                    true => 0,
                    false => glow(pictures(actor), &tables.glows),
                };
                self.shows.glow(id, glow);
            }
        }
        let mut actions = Vec::new();
        for moment in self.things.boards.update(dt, &self.texts) {
            match moment {
                Moment::Lands { big } => {
                    actions.push(Action::Sound(2838));
                    if big {
                        let start = Start::at(STAMPED, self.position(), GENERAL);
                        self.shows.effects.start(start);
                    }
                }
                // TODO: a full page tells its name only, not that of its last row as well, for that a line of messages.
                Moment::Is { name, sound } => {
                    actions.extend(sound.map(Action::Sound));
                    let line = self.texts.get("GAME_MONSTERSTAMP_COMPLETE");
                    self.message = Some(name + line);
                }
            }
        }
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_for_effects_decides() {
        let glows = HashMap::from([(1, [7501, 0]), (2, [7502, 0]), (3, [0, 3020])]);
        let mut worn = [0; 14];
        (worn[2], worn[5], worn[7]) = (1, 2, 3);
        assert_eq!(glow(&worn, &glows), 7502);
        worn[13] = 1;
        assert_eq!(glow(&worn, &glows), 7501);
        worn[13] = 3;
        assert_eq!(glow(&worn, &glows), 0);
        assert_eq!(glow(&[1], &glows), 7501);
    }
}
