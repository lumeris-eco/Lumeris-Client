//! Motions of a fight: which one gives way to which, and what comes after one.
//!
//! From eco.exe: a motion by what is done `0x903190` and `0x8d15d0`, the end of a clip `0x8f9a90`, speed `0x902540`,
//! falling and fading `0x8fa2d0` and `0x8fcc70`.

use super::{Actor, Kind, Special};
use crate::actor::Loader;
use crate::fight::{self, State, Swing};
use crate::look::{STAND, Tables, WALK};

impl Actor {
    /// Loads the clips of a fight, if they are not there yet.
    pub fn engage(&mut self, tables: &Tables, loader: &mut Loader) {
        if !self.fight.engaged {
            self.fight.engaged = true;
            if let Some(body) = self.body.clone() {
                self.dress(body, tables, loader);
            }
        }
    }

    /// Whether the clip that was asked for has ended or cannot be played.
    fn over(&self) -> bool {
        let Some(special) = self.special else {
            return true;
        };
        let figure = self.figure.as_ref().map(|(character, _)| character);
        !self.waiting && figure.is_none_or(|c| c.plays(special.motion) && c.ended(special.motion))
    }

    /// Whether nothing else may start now.
    pub fn holds(&self) -> bool {
        !self.fight.dead() && self.fight.holds() && !self.over()
    }

    /// Whether the clip says itself when it hits. Unknown counts as yes, until it is loaded.
    pub fn strikes(&self) -> bool {
        let figure = self.figure.as_ref().filter(|_| !self.waiting);
        let clip = self.special.zip(figure);
        clip.is_none_or(|(s, (character, _))| character.strikes(s.motion))
    }

    /// Does something with a column of [`Tables::act`]; `nth` of several clips. Gives false if what it does goes on.
    pub fn act(
        &mut self,
        what: usize,
        nth: usize,
        repeat: bool,
        force: bool,
        tables: &Tables,
        loader: &mut Loader,
    ) -> bool {
        let what = if what == STAND {
            self.fight.stands()
        } else {
            what
        };
        let motion = tables.act_nth(self.set, what, nth);
        self.start(what, motion, repeat, force, tables, loader)
    }

    /// [`Self::act`] with a clip of its own.
    pub fn start(
        &mut self,
        what: usize,
        motion: &'static str,
        repeat: bool,
        force: bool,
        tables: &Tables,
        loader: &mut Loader,
    ) -> bool {
        let running = match self.special {
            Some(special) => fight::rank(special.code),
            None if self.walks => fight::rank(WALK),
            None => fight::rank(STAND),
        };
        let ended = self.special.is_some() && self.over();
        if self.holds() || !(force || ended || fight::rank(what) <= running) {
            return false;
        }
        // Whoever rides does it from its own row, the mount from the first one (`0x903ba0`).
        if let Some(mount) = &mut self.mount {
            mount.act(what, 0, repeat, true, tables, loader);
        }
        let delay = self.fight.blows.front().map_or(0, |blow| blow.delay);
        self.settle();
        self.special = Some(Special {
            motion,
            repeat,
            rate: match what {
                _ if fight::SWINGS.contains(&what) => fight::swing_rate(delay),
                fight::HURT => 1.5,
                _ => self.haste(),
            },
            code: what,
        });
        if let Some((character, _)) = &mut self.figure {
            character.start_over();
        }
        self.engage(tables, loader);
        if !self.motions.contains(&motion)
            && let Some(body) = self.body.clone()
        {
            self.dress(body, tables, loader);
        }
        true
    }

    /// Everything goes faster around a skill (`0x902606`).
    fn haste(&self) -> f32 {
        match self.fight.state {
            State::Free | State::Chooses => 1.0,
            _ => 1.5,
        }
    }

    /// Every motion that starts ends what held the one before (`0x8feab0`).
    pub(super) fn settle(&mut self) {
        self.fight.slides = false;
        self.fight.swing = Swing::None;
        if self.fight.state == State::Uses {
            self.fight.state = State::Free;
        }
    }

    /// Stands at once, if it does something of a fight.
    pub fn stand(&mut self) {
        if let Some(mount) = &mut self.mount {
            mount.stand();
        }
        if self.special.is_some_and(|s| s.code != 0) {
            self.special = None;
            self.settle();
        }
    }

    /// Ends a motion that repeats.
    pub fn rest(&mut self) {
        if let Some(mount) = &mut self.mount {
            mount.rest();
        }
        self.special = self.special.filter(|s| s.code != 0 || !s.repeat);
    }

    /// Whether walking does not end what it does.
    pub(super) fn stays(&self) -> bool {
        self.fight.dead() || self.fight.holds() || self.fight.state == State::Casts
    }

    /// Goes on with what follows a clip that has ended.
    pub(super) fn go_on(&mut self, tables: &Tables) {
        let Some(special) = self.special.filter(|s| s.code != 0 && !s.repeat) else {
            return;
        };
        if !self.over() {
            return;
        }
        // What has not hit until now does so at the end: its clip was not there.
        self.fight.struck |= self.fight.swing == Swing::Raised || !self.fight.works.is_empty();
        self.settle();
        let usual = |what| Some((what, tables.act(self.set, what)));
        let next = match special.code {
            _ if self.fight.state == State::Casts => {
                let own = self.fight.casting.and_then(|c| c.motion);
                own.map(|motion| (fight::CASTING, motion))
                    .or_else(|| usual(fight::CASTING))
            }
            fight::CAST => usual(fight::CASTING),
            fight::DRAW_BOW => usual(fight::BOW_DRAWN),
            fight::DRAW_GUN => usual(fight::GUN_DRAWN),
            fight::FALL => {
                // TODO: NPCs that fight fade too, add them when the server sends one.
                self.fight.fades = matches!(self.kind, Kind::Monster { .. });
                usual(fight::DEAD)
            }
            code if fight::SWINGS.contains(&code) => usual(fight::READY),
            _ => None,
        };
        self.special = next.map(|(code, motion)| Special {
            motion,
            repeat: true,
            rate: self.haste(),
            code,
        });
    }

    /// Other states. Whoever dies here waits for the blow that kills, unless it was dead before anyone saw it.
    pub fn become_so(&mut self, words: [u32; 12], tables: &Tables, loader: &mut Loader) {
        let dead = self.fight.dead();
        self.fight.words = words;
        match (dead, self.fight.dead()) {
            (false, true) => {
                self.fight.state = State::Free;
                self.fight.casting = None;
                if self.alpha == 0.0 {
                    self.act(fight::FALL, 0, false, true, tables, loader);
                }
            }
            (true, false) => {
                self.fight.fades = false;
                self.act(fight::RISE, 0, false, true, tables, loader);
            }
            _ => {}
        }
    }

    /// Whether it lies there, or falls.
    pub fn lies(&self) -> bool {
        self.special
            .is_some_and(|s| matches!(s.code, fight::FALL | fight::DEAD))
    }

    /// Whether anything of it can be seen.
    pub fn visible(&self) -> bool {
        self.near && !(self.fight.fades && self.alpha <= 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::Wardrobe;
    use crate::fight::{DEAD, FALL, HURT, READY, SWINGS};
    use crate::scenery::Land;
    use crate::walk::{Gait, Walker};
    use eco_protocol::map::Spot;
    use std::path::Path;

    #[test]
    fn a_monster_strikes_and_falls() {
        let data = Path::new("../../data");
        let land = Land::load(data, 10_023_000).unwrap();
        let mut wardrobe = Wardrobe::open(data).unwrap();
        let tables = wardrobe.tables.clone();
        let mut loader = Loader::start(data.into());
        let spot = Spot {
            cell: (139, 136),
            direction: 0,
        };
        let walker = Walker::new(&land.map, spot);
        let monster = &tables.monsters[&10_000_000];
        let (level, color) = (1, None);
        let mut actor = Actor::new(Kind::Monster { level, color });
        actor.set = monster.set;
        actor.alpha = 1.0;
        actor.fight.engaged = true;
        let clips: Vec<_> = [STAND]
            .into_iter()
            .chain(fight::ALL)
            .map(|what| tables.act(actor.set, what))
            .collect();
        let figure = wardrobe.creature(monster.pict, &clips).unwrap();
        actor.figure = Some((figure, Vec::new()));
        actor.motions = clips;
        let go = |actor: &mut Actor, seconds: f32| {
            for _ in 0..(seconds * 60.0) as i32 {
                actor.update(1.0 / 60.0, &walker, 0, 9, &tables);
            }
        };

        let blow = fight::Blow {
            kind: 0,
            hit: Default::default(),
            delay: 3000,
            nth: 0,
        };
        actor.fight.blows.push_back(blow);
        assert!(actor.act(SWINGS[0], 0, false, false, &tables, &mut loader));
        actor.fight.swing = Swing::Raised;
        go(&mut actor, 0.1);
        // Nothing gets in between, and then it hits and stands ready.
        assert!(!actor.act(HURT, 0, false, false, &tables, &mut loader));
        assert!(actor.holds() && !actor.fight.struck);
        go(&mut actor, 3.0);
        assert!(actor.fight.struck && !actor.holds());
        assert_eq!(actor.special.map(|s| s.code), Some(READY));

        // An emote in the very frame in which the blow ends does not leave it hanging.
        assert!(actor.act(SWINGS[0], 0, false, false, &tables, &mut loader));
        actor.fight.swing = Swing::Struck;
        while actor.holds() {
            go(&mut actor, 0.02);
        }
        assert_eq!(actor.fight.swing, Swing::Struck);
        actor.perform(111, false, 10, false, &tables, &mut loader);
        assert_eq!(actor.fight.swing, Swing::None);

        assert!(actor.act(HURT, 0, false, false, &tables, &mut loader));
        actor.fight.words[0] = 0x200;
        assert!(actor.act(FALL, 0, false, true, &tables, &mut loader));
        go(&mut actor, 5.0);
        assert_eq!(actor.special.map(|s| s.code), Some(DEAD));
        assert!(!actor.visible() && actor.lies());
        assert!(!actor.act(HURT, 0, false, false, &tables, &mut loader));
        actor.become_so([0; 12], &tables, &mut loader);
        go(&mut actor, 5.0);
        assert!(actor.special.is_none() && actor.visible());

        // What slides goes on on the way, and ends there.
        let clip = tables.act(actor.set, fight::USE);
        assert!(actor.start(fight::USE, clip, true, true, &tables, &mut loader));
        actor.fight.slides = true;
        let mut walker = walker.clone();
        walker.go(land.map.centre((142, 136)).into(), Some(Gait::Run), None);
        walker.rush = 5.0;
        actor.update(0.1, &walker, 0, 9, &tables);
        assert!(actor.special.is_some_and(|s| s.code == fight::USE));
        walker.update(0.1, &land.map);
        assert!(walker.gait.is_some());
        walker.update(0.1, &land.map);
        actor.update(0.1, &walker, 0, 9, &tables);
        assert!(walker.gait.is_none() && actor.special.is_none());
    }
}
