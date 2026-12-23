//! The part of the map screen about fights between players.

use super::*;
use crate::arena::{self, Stands};
use crate::defence::{self, Defence};
use crate::faction::{self, Factions};
use crate::fight::FEIGNS;
use crate::icons::{self, Icons};
use crate::recycle::{self, Recycling};
use crate::social_ui::Choice;
use crate::text::BROWN;
use crate::ui::{Sheet, Sprite};
use eco_protocol::recycle::Recycle;
use eco_protocol::war::{War, in_area};

#[derive(Default)]
pub struct Wars {
    factions: Factions,
    pub icons: Icons,
    pub(super) recycling: Recycling,
    pub(super) defence: Defence,
    /// Packets for the next frame.
    asks: Vec<Vec<u8>>,
}

impl Field {
    pub(super) fn hear_war(&mut self, war: War, tables: &Tables) -> Vec<Action> {
        match war {
            War::Mode(actor, modes) => {
                let other = self.others.get_mut(&actor).map(|(_, one)| one);
                let own = Some(&mut self.own).filter(|_| actor == self.id);
                if let Some(someone) = own.or(other) {
                    someone.camp.modes = modes;
                }
            }
            War::Power(power) => self.wars.factions.hear(power),
            war => {
                let about = (&tables.lore.orders, &*self.texts);
                let defence = &mut self.wars.defence;
                for text in defence.hear(war, self.map, &mut self.desktop, about) {
                    self.company.announce(0, &text);
                }
            }
        }
        Vec::new()
    }

    pub(super) fn hear_recycle(&mut self, news: Recycle, tables: &Tables) -> Vec<Action> {
        let deeds = (self.wars.recycling).hear(news, &mut self.desktop, &self.texts);
        self.message = self.wars.recycling.message.take().or(self.message.take());
        self.manage(deeds, tables)
    }

    /// A row of the menu, or the same one in that of the own character.
    pub(super) fn toggle_wars(&mut self, row: u16) {
        let (wars, desktop) = (&mut self.wars, &mut self.desktop);
        let ask = match row {
            menu::FACTIONS => wars.factions.toggle(desktop),
            _ => wars.recycling.toggle(desktop),
        };
        wars.asks.extend(ask);
    }

    /// Something in one of these windows.
    pub(super) fn use_wars(
        &mut self,
        used: Command,
        tables: &Tables,
        text: &Text,
    ) -> Option<Vec<Action>> {
        let (wars, desktop) = (&mut self.wars, &mut self.desktop);
        match used.0 {
            faction::WINDOW => wars.factions.command(used, desktop),
            window if recycle::WINDOWS.contains(&window) => {
                let given = (tables, &*self.texts, text);
                let deed = (wars.recycling).command(used, desktop, &self.bag, given);
                return Some(self.manage(deed, tables));
            }
            window if icons::WINDOWS.contains(&window) => {
                if used == (icons::WINDOW, icons::FILTER) {
                    let kinds = Icons::kinds(&self.texts).into_iter().zip(0..);
                    let choice = |n| Choice::Journey(icons::TYPES, n);
                    let rows = kinds.map(|(name, n)| (name, BROWN, choice(n)));
                    (self.company.ui).open_menu(rows.collect(), desktop, text);
                } else if let Some(end) = wars.icons.command(used, desktop, &self.texts, text) {
                    let key = format!("GAME_STATUSICONWND_{end}");
                    self.notice(self.texts.get(&key).to_owned());
                }
            }
            window if defence::WINDOWS.contains(&window) => {
                if wars.defence.command(used, desktop, &tables.lore.orders)
                    && !self.hud.enlarge_map(desktop)
                {
                    self.notice(self.texts.get("GAME_MINIMAP_OPENERROR").to_owned());
                }
            }
            _ => return None,
        }
        Some(Vec::new())
    }

    pub(super) fn update_wars(&mut self, tables: &Tables) -> Vec<Action> {
        let mut asks = std::mem::take(&mut self.wars.asks);
        let defence = &mut self.wars.defence;
        if let Some(place) = &mut self.place {
            let (player, orders) = (&mut place.player, &tables.lore.orders);
            let cell = player.walker.cell();
            for (id, given, n) in defence.update(self.map, cell, &mut self.desktop, orders) {
                // The server has to know the place first.
                asks.extend(player.turn(player.walker.degrees(), &place.land.map));
                asks.push(in_area(id, given, n));
            }
        }
        let music = defence.music().map(Action::Music);
        asks.into_iter().map(Action::Send).chain(music).collect()
    }

    pub(super) fn prepare_wars(&mut self, painter: &Painter, tables: &Tables) {
        let (wars, desktop) = (&mut self.wars, &mut self.desktop);
        wars.factions.prepare(desktop, &self.texts, painter);
        wars.icons.prepare(desktop, &self.texts, painter);
        let about = (&tables.lore.orders, &*self.texts);
        wars.defence.prepare(desktop, about, painter);
        // Guess: the original has an effect there, 0x14F5 (`0x790330`). This is the goal of the auto run.
        let marks = wars.defence.marks.iter().map(|&cell| hud::Mark {
            sprite: Sprite(Sheet::Frames, [129, 84, 12, 12]),
            cell,
            tip: String::new(),
        });
        self.hud.marks[1].extend(marks);
        if self.company.ui.priorities != wars.icons.priorities {
            self.company.ui.priorities = wars.icons.priorities.clone();
        }
    }

    /// Whether somebody is in the party of the player, or belongs to one who is (`0x90e580`).
    fn in_party(&self, id: u32, actor: &Actor) -> bool {
        let person = match self.pets.owner(id) {
            Some(owner) if owner == self.id => self.company.circle.me,
            Some(owner) => self.others.get(&owner).map_or(0, |(_, one)| one.person),
            None => actor.person,
        };
        let mut party = self.company.circle.members.iter();
        person > 0 && party.any(|p| p.id == person)
    }

    /// The player, the party, and the pets of both.
    pub(super) fn is_ours(&self, id: u32, actor: &Actor) -> bool {
        id == self.id || self.pets.owner(id) == Some(self.id) || self.in_party(id, actor)
    }

    pub(super) fn stands(&self, id: u32, actor: &Actor) -> Stands {
        if matches!(actor.kind, Kind::Monster { .. }) {
            return Stands::Enemy;
        }
        let ours = self.is_ours(id, actor);
        // Pets of the party never fight the player.
        if id == self.id || ours && actor.kind == Kind::Pet {
            return Stands::Friend;
        }
        let out = actor.fight.dead() || actor.fight.words[5] & FEIGNS != 0;
        arena::stands(&self.own.camp, &actor.camp, ours, out)
    }

    /// Of the name over somebody.
    /// TODO: pets in a house have the colours of those outside, tell maps of kind 0x11 apart for blue ones.
    pub(super) fn name_color(&self, id: u32, actor: &Actor, pointed: Option<u32>) -> u32 {
        match actor.kind {
            _ if pointed == Some(id) => arena::POINTED,
            Kind::Player | Kind::Pet => {
                let party = id != self.id && self.in_party(id, actor);
                arena::color(&actor.camp, party)
            }
            _ => actor.color(self.look.level),
        }
    }
}
