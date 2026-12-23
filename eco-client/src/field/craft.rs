//! The part of the map screen that is about making items.
//!
//! From eco.exe: `0x8598e0`, `0x85a580`, `0x85a5d0`, `0x85a570`, `0x859fc0`, `0x868a70`, `0x81f2f0`.

use super::*;
use crate::effect::Start;
use crate::exchange::{self, Exchange};
use crate::recipe_ui::{self, RecipeUi, Wish};
use crate::refine::{self, Refine, What};
use crate::synthesis::{self, Synthesis, Used};
use eco_protocol::craft::{Craft, SYNTHESIS_CLOSED};

#[derive(Default)]
pub(super) struct Crafts {
    synthesis: Synthesis,
    pub(super) recipes: RecipeUi,
    exchange: Exchange,
    refine: Option<Refine>,
    /// What shows at the player as long as a slot or a card is made.
    effect: Option<u32>,
}

/// While a slot or a card is made (`0x728b80`).
const MOTION: u16 = 0x24B;
const EFFECT: u32 = 0x141B;

impl Crafts {
    /// With death too. The recipes stay until another map (`0x6074f0`, `0x606f20`). Different here: the client leaves the
    /// exchange to its script, which has ended with death.
    pub(super) fn close(&mut self, desktop: &mut Desktop) -> Vec<refine::Used> {
        let deeds = [self.synthesis.close(desktop), self.exchange.close(desktop)];
        let deeds = deeds.into_iter().flatten().map(refine::Used::Deed);
        deeds
            .chain(Refine::close(&mut self.refine, desktop))
            .collect()
    }

    pub(super) fn prepare(
        &mut self,
        desktop: &mut Desktop,
        shelf: &mut Shelf,
        known: (&Skills, &mut Icons, &Learnt),
        levels: (u8, u8),
        painter: &Painter,
    ) {
        self.exchange.prepare(desktop, shelf, painter);
        if let Some(refine) = &mut self.refine {
            refine.prepare(levels, desktop, shelf, painter);
        }
        self.synthesis.prepare(desktop, shelf, painter);
        self.recipes.prepare(desktop, shelf, known, painter);
    }
}

/// What the windows look into, without the windows themselves.
macro_rules! shelf {
    ($field:ident, $tables:ident) => {
        Shelf {
            wearer: $field.wearer(),
            bag: &$field.bag,
            stock: &mut $field.stock,
            tables: $tables,
            texts: &$field.texts,
            loader: &$field.loader,
        }
    };
}

impl Field {
    /// Base and job.
    pub(super) fn own_levels(&self) -> (u8, u8) {
        let own = &self.me;
        let job = own.levels.job(own.job, own.joint);
        (own.levels.level as u8, job as u8)
    }

    /// An item in one of these windows, to tell about it.
    pub(super) fn made_of(
        &mut self,
        window: u16,
        control: u16,
        id: u32,
        tables: &Tables,
    ) -> Option<item::Item> {
        let shelf = shelf!(self, tables);
        let (crafts, desktop) = (&self.crafts, &mut self.desktop);
        let kind = match window {
            synthesis::WINDOW | recipe_ui::RECIPE => id,
            recipe_ui::CATALOGUE | recipe_ui::SEARCH => crafts.recipes.kind(window, id)?,
            exchange::WINDOW => match crafts.exchange.at(control, desktop, &shelf)? {
                (0, id) => return shelf.bag.get(id).cloned(),
                (_, kind) => kind,
            },
            _ if refine::WINDOWS.contains(&window) => {
                return crafts.refine.as_ref()?.item(id, &shelf);
            }
            _ => return None,
        };
        Some(stock::as_new(kind, tables))
    }

    /// What was clicked in the lists, and what runs out.
    pub(super) fn update_crafts(&mut self, dt: f32, tables: &Tables) -> Vec<Action> {
        let levels = self.own_levels();
        let shelf = shelf!(self, tables);
        let (crafts, desktop) = (&mut self.crafts, &mut self.desktop);
        crafts.recipes.mouse(desktop, &shelf);
        let used = Refine::update(&mut crafts.refine, dt, levels, desktop, &shelf);
        self.refined(used, tables)
    }

    pub(super) fn refined(&mut self, used: Vec<refine::Used>, tables: &Tables) -> Vec<Action> {
        let mut deeds = Vec::new();
        for used in used {
            match used {
                refine::Used::Deed(deed) => deeds.push(deed),
                refine::Used::Say(line) => self.message = Some(line),
                refine::Used::Begin => {
                    self.own
                        .perform(MOTION, false, 10, false, tables, &mut self.loader);
                    let effects = &mut self.shows.effects;
                    self.crafts.effect = Some(effects.start(Start::on(EFFECT, self.id, 0)));
                }
                refine::Used::End => {
                    if let Some(effect) = self.crafts.effect.take() {
                        self.shows.effects.stop(effect);
                    }
                }
            }
        }
        self.manage(deeds, tables)
    }

    pub(super) fn hear_craft(&mut self, news: Craft, tables: &Tables) -> Vec<Action> {
        let shelf = shelf!(self, tables);
        let (crafts, desktop) = (&mut self.crafts, &mut self.desktop);
        match news {
            Craft::Synthesis {
                skill, level, paid, ..
            } => {
                let why = crafts.synthesis.open((skill, level, paid), desktop, &shelf);
                if let Some(why) = why {
                    self.message = Some(self.texts.get(why).to_owned());
                    return vec![Action::Send(SYNTHESIS_CLOSED.to_vec())];
                }
            }
            Craft::Made(words) => {
                crafts.recipes.made.all(&words);
                crafts.recipes.refresh(tables);
            }
            Craft::MadeNow(recipes) => {
                crafts.recipes.made.more(recipes);
                crafts.recipes.refresh(tables);
            }
            Craft::Catalogue => crafts.recipes.open(desktop, &shelf),
            Craft::Exchange(choice) => {
                let deed = crafts.exchange.open(choice, desktop, &shelf);
                return self.manage(deed, tables);
            }
            Craft::Exchanged => crafts.exchange.done(),
            Craft::Slots(offer) => {
                let used = Refine::open(&mut crafts.refine, What::Slots, offer, desktop, &shelf);
                return self.refined(used, tables);
            }
            Craft::Cards(offer) => {
                let used = Refine::open(&mut crafts.refine, What::Cards, offer, desktop, &shelf);
                return self.refined(used, tables);
            }
            Craft::SlotAdded(result, rate) => {
                let answer = (What::Slots, result, rate);
                let used = Refine::answer(&mut crafts.refine, answer, desktop, &shelf);
                return self.refined(used, tables);
            }
            Craft::CardMade(result, rate) => {
                let answer = (What::Cards, result, rate);
                let used = Refine::answer(&mut crafts.refine, answer, desktop, &shelf);
                return self.refined(used, tables);
            }
        }
        Vec::new()
    }

    /// Nothing if the window was none of these.
    pub(super) fn use_crafts(
        &mut self,
        (window, control): Command,
        tables: &Tables,
        text: &Text,
    ) -> Option<Vec<Action>> {
        let shelf = shelf!(self, tables);
        let (crafts, desktop) = (&mut self.crafts, &mut self.desktop);
        let mut deeds = Vec::new();
        if window == synthesis::WINDOW {
            match crafts
                .synthesis
                .command(control, desktop, &self.bag, tables)
            {
                Used::Deeds(done) => deeds = done,
                Used::Recipe(id) => {
                    let kind = tables.making.recipes[&id].products[0].kind;
                    crafts.recipes.show(kind, Some(id), None, desktop, &shelf);
                }
            }
        } else if (window, control) == (INFO, item_info::RECIPE) {
            let kind = self.details.shown()?.kind;
            crafts.recipes.show(kind, None, None, desktop, &shelf);
        } else if recipe_ui::WINDOWS.contains(&window) {
            match crafts.recipes.command((window, control), desktop, &shelf) {
                Wish::None => {}
                Wish::Say(name) => self.message = Some(self.texts.get(name).to_owned()),
                Wish::Choose(rows) => {
                    let rows = rows.into_iter().zip(0..).collect();
                    self.choose_from(recipe_ui::CATALOGUE, rows, text);
                }
            }
        } else if window == exchange::WINDOW {
            deeds.extend(crafts.exchange.command(control, desktop, &shelf));
        } else if refine::WINDOWS.contains(&window) {
            let command = (window, control);
            let used = Refine::command(&mut crafts.refine, command, desktop, &shelf, text);
            return Some(self.refined(used, tables));
        } else {
            return None;
        }
        Some(self.manage(deeds, tables))
    }
}
