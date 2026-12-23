//! The part of the map screen that is about macros, shortcuts and trying things on.
//!
//! From eco.exe: using a shortcut `0x7d8140`, with words `0x888760` and `0x888930`.

use super::*;
use crate::figure::Figure;
use crate::macros::{Names, Pick};
use crate::social_ui::Choice;
use crate::ui::Drop;
use std::path::PathBuf;

impl Field {
    /// `old`: what a first set of its own starts with.
    pub fn open_macros(
        &mut self,
        folder: PathBuf,
        slot: usize,
        set: &str,
        old: bar::Slots,
        tables: &Tables,
    ) {
        self.bar.slots = self.macros.open(folder, slot, set, &tables.words.keys, old);
    }

    /// Where the memos about monsters are.
    pub fn keep_memos(&mut self, folder: PathBuf) {
        self.journey.note.keep_in(folder);
    }

    /// What was clicked twice, or is on a key.
    pub(super) fn use_shortcuts(&mut self, tables: &Tables, text: &Text) -> Vec<Action> {
        let (skills, desktop) = (&self.skills, &mut self.desktop);
        let names = Names { skills, tables };
        if let Some(Drop {
            item,
            from,
            to: Some((macros::WINDOW, control)),
        }) = desktop.dropped
            && let Some(entry) = bar::dropped(item, from, &self.bag)
        {
            desktop.dropped = None;
            self.macros.drop(control, entry, &self.bar.slots, names);
        }
        let used = self.bar.mouse(&self.bag, desktop);
        if std::mem::take(&mut self.bar.changed) {
            self.macros.save(&self.bar.slots, names);
        }
        let packets = match used {
            Some(bar::Entry::Skill(id, level)) if self.learnt.knows(id) => {
                self.use_skill(id, level)
            }
            Some(bar::Entry::Skill(..)) => {
                let line = self.texts.get("GAME_SKILL_USE_ERR_NOTSTATE").to_owned();
                self.notice(line);
                Vec::new()
            }
            Some(bar::Entry::Item(kind)) => {
                self.use_kind(kind);
                Vec::new()
            }
            Some(entry @ bar::Entry::Gesture(_)) => {
                let line = names.line(entry);
                return self.say(0, &line, tables, text);
            }
            None => Vec::new(),
        };
        packets.into_iter().map(Action::Send).collect()
    }

    /// As with two clicks on it in the bag, but never into a warehouse or a trade.
    fn use_kind(&mut self, kind: u32) {
        let item = bar::item(kind, &self.bag).map(|id| (bar::WINDOW, id));
        self.desktop.twice = item.or(self.desktop.twice);
    }

    /// Several skills have the same name: the one that the character knows.
    pub(super) fn use_named_skill(&mut self, name: &str, level: u8) -> Vec<Action> {
        let known = self.skills.values().find(|s| {
            s.level == level && s.active && s.name == name && self.learnt.learnt(s.id) >= level
        });
        let Some(id) = known.map(|s| s.id) else {
            return Vec::new();
        };
        let packets = self.use_skill(id, level);
        packets.into_iter().map(Action::Send).collect()
    }

    pub(super) fn use_named_item(&mut self, name: &str, tables: &Tables) {
        let named = |kind| tables.items.get(&kind).is_some_and(|row| row.name == name);
        let kind = self.bag.items.iter().map(|i| i.kind).find(|k| named(*k));
        if let Some(kind) = kind {
            self.use_kind(kind);
        }
    }

    pub(super) fn use_macros(&mut self, command: Command, tables: &Tables, text: &Text) {
        let (slots, desktop) = (&mut self.bar.slots, &mut self.desktop);
        let names = Names {
            skills: &self.skills,
            tables,
        };
        let first = &tables.words.keys;
        match command {
            (bar::WINDOW, bar::MACROS) => self.macros.toggle(desktop, &self.texts),
            (bar::WINDOW, button) => self.macros.step(button == bar::NEXT, slots, names),
            _ => match self
                .macros
                .command(command, slots, desktop, &self.texts, first, names)
            {
                Ok(rows) => {
                    let rows = rows.into_iter();
                    let rows = rows.map(|(name, color, pick)| (name, color, Choice::Macro(pick)));
                    self.company.ui.open_menu(rows.collect(), desktop, text);
                }
                Err(why) => self.message = Some(self.texts.get(why).to_owned()),
            },
        }
    }

    pub(super) fn pick_macro(&mut self, pick: Pick, tables: &Tables, text: &Text) {
        let (slots, desktop) = (&mut self.bar.slots, &mut self.desktop);
        let names = Names {
            skills: &self.skills,
            tables,
        };
        self.macros
            .pick(pick, slots, desktop, (&self.texts, text), names);
    }

    /// Whether the button was one that has to do with trying things on.
    pub(super) fn try_on(&mut self, command: Command, tables: &Tables) -> bool {
        let desktop = &mut self.desktop;
        if command.0 == fitting::WINDOW {
            self.fitting.command(command.1, desktop, tables);
            return true;
        }
        let shown = self.details.preview(command, desktop);
        let shown = shown.or_else(|| self.shop.preview(command, desktop));
        let shown = shown.or_else(|| self.mall.preview(command, desktop));
        let Some((item, at)) = shown.or_else(|| self.stalls.preview(command, desktop)) else {
            return false;
        };
        let (look, texts) = (&self.look, self.texts.as_ref());
        let row = tables.items.get(&item.0);
        let name = row.map_or("", |r| &r.name);
        let what = (item.0, name);
        if self
            .tryon
            .try_on(what, command.0, look.gender, desktop, texts)
        {
            self.fitting.close(desktop);
        } else {
            self.tryon.close(desktop);
            self.fitting.try_on(item, (command.0, at), desktop);
        }
        true
    }

    /// The windows for faces and hair.
    pub(super) fn use_tryon(
        &mut self,
        command: Command,
        tables: &Tables,
        text: &Text,
    ) -> Vec<Action> {
        let (own, letters) = (self.look.face, (self.texts.as_ref(), text));
        match self.tryon.command(command, own, &mut self.desktop, letters) {
            Ok(deed) => self.manage(deed, tables),
            Err(message) => {
                self.message = Some(message);
                Vec::new()
            }
        }
    }

    /// Whether the button was one that has to do with changing an item.
    pub(super) fn change_item(
        &mut self,
        command: Command,
        tables: &Tables,
    ) -> Option<Vec<stock::Deed>> {
        let (shown, busy) = (self.details.shown().map(|i| i.id), self.busy());
        let shelf = Shelf {
            wearer: self.wearer(),
            bag: &self.bag,
            stock: &mut self.stock,
            tables,
            texts: &self.texts,
            loader: &self.loader,
        };
        let desktop = &mut self.desktop;
        self.change.command(command, shown, busy, desktop, &shelf)
    }

    pub(super) fn figure_arrived(
        &mut self,
        ticket: u32,
        mut figure: Option<std::io::Result<crate::character::Character>>,
        renderer: &Renderer,
    ) {
        let figures = [
            self.fitting.figure(),
            self.details.side.figure(),
            self.tryon.figure(),
            self.gear.dem.figure(),
            self.pets.talks.preview.figure(),
            self.journey.note.figure(),
        ];
        for wanted in figures.into_iter().flatten() {
            figure = figure.and_then(|f| wanted.actor.arrive(ticket, f, renderer));
        }
    }

    pub(super) fn show_figures(&mut self, dt: f32, tables: &Tables) {
        let wearer = self.wearer();
        let Some(place) = &self.place else { return };
        let who = (&self.look, &self.bag, &wearer);
        let (map, control) = (&place.land.map, self.keys.control);
        let (desktop, loader) = (&mut self.desktop, &mut self.loader);
        self.fitting
            .update(dt, control, who, map, desktop, (tables, loader));
        self.tryon
            .update(dt, control, who, map, desktop, (tables, loader));
        let item = self.details.shown().cloned();
        let side = &mut self.details.side;
        side.update(dt, item.as_ref(), control, map, desktop, (tables, loader));
        let talks = &mut self.pets.talks;
        let (item, preview) = (talks.item, &mut talks.preview);
        preview.letter = self.company.shown.letter;
        preview.update(dt, item, control, map, desktop, (tables, loader));
        let own = || Body::Person(Box::new(self.look.clone()), self.outfit.clone());
        let note = &mut self.journey.note;
        note.update(dt, own, control, map, desktop, (tables, loader));
    }

    /// Those that the mouse is over.
    fn figures(&mut self) -> [Option<(bool, &mut Figure)>; 5] {
        let desktop = &mut self.desktop;
        let (fitting, side) = (self.fitting.over(desktop), self.details.side.over(desktop));
        let tried = self.tryon.over(desktop);
        let preview = &mut self.pets.talks.preview;
        let talk = preview.over(desktop);
        let note = &mut self.journey.note;
        let sight = note.over(desktop);
        [
            self.tryon.figure().map(|f| (tried, f)),
            self.fitting.figure().map(|f| (fitting, f)),
            self.details.side.figure().map(|f| (side, f)),
            preview.figure().map(|f| (talk, f)),
            note.figure().map(|f| (sight, f)),
        ]
    }

    /// The right button turns them.
    pub(super) fn turn_figures(&mut self, down: bool) {
        let at = self.desktop.cursor;
        for (over, figure) in self.figures().into_iter().flatten() {
            match down {
                true if over => figure.view.press(at),
                true => {}
                false => figure.view.release(),
            }
        }
    }

    pub(super) fn wheel_figures(&mut self, up: f32) {
        for (_, figure) in self.figures().into_iter().flatten().filter(|f| f.0) {
            figure.view.wheel = up;
        }
    }
}
