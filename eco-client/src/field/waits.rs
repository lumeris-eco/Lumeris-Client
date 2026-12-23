//! Waiting motions, the motions of the secure login and boosts in the map screen.
//!
//! From eco.exe: `0x867850`, `0x81abb0`, `0x8c2a30`.

use super::*;
use eco_protocol::own::{self, Own};
use std::time::Instant;

impl Field {
    pub(super) fn hear_own_things(&mut self, own: Own, tables: &Tables) {
        match own {
            Own::Waits { actor, row } => self.wait_like(actor, row, tables),
            Own::Special(on) => self.company.ui.waits.special = on,
            Own::Boost {
                slot,
                item,
                seconds,
            } => self
                .company
                .boosts
                .hear(slot, item, seconds, Instant::now()),
        }
    }

    /// Somebody stands and moves in another way from now on.
    fn wait_like(&mut self, actor: u32, row: u16, tables: &Tables) {
        let Some(race) = tables.words.waiting(row) else {
            return;
        };
        if actor == self.id {
            self.look.wait = row;
            self.dress(tables);
            let line = match race == self.look.race {
                true => "GAME_ACTCMD_DEFAULT",
                false => "GAME_ACTCMD_CHANGE",
            };
            self.notice(self.texts.get(line).to_owned());
        } else if let Some((_, someone)) = self.others.get_mut(&actor)
            && let Some(Body::Person(look, outfit)) = &someone.body
        {
            let (mut look, outfit) = (look.clone(), outfit.clone());
            look.wait = row;
            someone.dress(Body::Person(look, outfit), tables, &mut self.loader);
        }
    }

    pub(super) fn ask_to_wait(&mut self, n: usize, tables: &Tables) -> Vec<Action> {
        let Some(wait) = tables.words.waits.get(n) else {
            return Vec::new();
        };
        self.know_waits(tables);
        let ui = &mut self.company.ui;
        match ui.waits.ask(wait, ui.clock) {
            Ok(true) => return vec![Action::Send(own::wait(wait.row))],
            Ok(false) => {}
            Err(line) => self.notice(self.texts.get(line).to_owned()),
        }
        Vec::new()
    }

    /// For the windows, which show what is chosen.
    pub(super) fn know_waits(&mut self, tables: &Tables) {
        let waits = &mut self.company.ui.waits;
        waits.race = self.look.race;
        waits.chosen = tables.words.waiting(self.look.wait);
    }

    /// TODO: the original also asks whether to open a site there; no server that lets anybody in here forbids them.
    pub(super) fn move_specially(&mut self, motion: u16, repeat: bool) -> Vec<Action> {
        if self.company.ui.waits.special {
            return vec![Action::Send(map::act(motion, repeat))];
        }
        let line = self.texts.get("GAME_EMOCMD_OTP_ERR");
        self.message = Some(line.replace("$r", "\n"));
        Vec::new()
    }
}
