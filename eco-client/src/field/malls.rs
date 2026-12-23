//! The part of the map screen that is about the shops of the menu.

use super::*;

impl Field {
    pub(super) fn use_malls(
        &mut self,
        command: Command,
        tables: &Tables,
        text: &Text,
    ) -> Vec<Action> {
        if self.try_on(command, tables) {
            return Vec::new();
        }
        if command.1 == mall::LIST {
            let desktop = &mut self.desktop;
            self.company.ui.open_menu(self.mall.list(), desktop, text);
            let at = desktop.window(command.0).map(|w| w.at);
            if let (Some((x, y)), Some(list)) = (at, desktop.window(social_ui::POPUP)) {
                list.at = (x + mall::LIST_AT.0, y + mall::LIST_AT.1);
            }
            return Vec::new();
        }
        let (desktop, bag) = (&mut self.desktop, &self.bag);
        let deeds = self
            .mall
            .command(command, desktop, bag, tables, (&self.texts, text));
        self.message = self.mall.message.take().or(self.message.take());
        self.manage(deeds, tables)
    }

    pub(super) fn use_cards(
        &mut self,
        command: Command,
        tables: &Tables,
        text: &Text,
    ) -> Vec<Action> {
        let deed = if command.0 == INFO {
            let item = self.details.shown().and_then(|i| self.bag.get(i.id));
            self.cards.ask(item, self.busy(), &self.texts)
        } else {
            let letters = (self.texts.as_ref(), text);
            self.cards
                .command(command, &mut self.desktop, &self.bag, letters)
        };
        self.manage(deed, tables)
    }
}
