//! What a fight is made of: what somebody who fights has to do, whom the player fights, and the rules for it.
//!
//! From eco.exe: blows `0x8be500`, `0x8bd130` and `0x9004f0`, what is seen of a hit `0x8f8640` and `0x8c0a50`, orders `0x9132a0`,
//! `0x912f20` and `0x91c5f0`, when one may attack `0x914010` or use a skill `0x915090`, giving up `0x915520`, lines and cells
//! `0x8f5610`, `0x8f5260` and `0x8f8400`, motions that give way to others `0x8d15d0`.

use crate::arena::Stands;
use crate::look::STAND;
use crate::tints::Tints;
use eco_assets::map::Map;
use eco_assets::ssp;
use eco_protocol::fight::Hit;
use std::collections::VecDeque;

/// Columns of [`crate::look::Tables::act`].
const SIT: usize = 3;
pub const READY: usize = 4;
pub const CAST: usize = 29;
pub const USE: usize = 30;
pub const HURT: usize = 31;
pub const FALL: usize = 32;
pub const DEAD: usize = 33;
pub const RISE: usize = 34;
pub const DRAW_BOW: usize = 36;
pub const BOW_DRAWN: usize = 37;
pub const CASTING: usize = 38;
pub const DRAW_GUN: usize = 40;
pub const GUN_DRAWN: usize = 41;
/// Blow, slash and stab, and the same when they are critical.
pub const SWINGS: [usize; 6] = [26, 27, 28, 44, 45, 46];
/// What somebody needs at hand as soon as there is a fight.
pub const ALL: [usize; 22] = [
    READY, 26, 27, 28, CAST, USE, HURT, FALL, DEAD, RISE, 35, DRAW_BOW, BOW_DRAWN, CASTING, 39,
    DRAW_GUN, GUN_DRAWN, 44, 45, 46, 47, 64,
];

/// Flags of a [`Hit`].
pub const HP: u32 = 1;
pub const MP: u32 = 2;
pub const SP: u32 = 4;
/// Nothing is lost, and nobody is seen to be hit.
pub const HARMLESS: u32 = 8;
/// With one of the first three: gained and not lost.
pub const HEALS: [u32; 3] = [0x10, 0x20, 0x40];
pub const CRITICAL: u32 = 0x100;
pub const MISS: u32 = 0x200;
pub const AVOID: u32 = 0x400 | 0x800;
pub const GUARD: u32 = 0x1000;
pub const SPARK: u32 = 0x2000;
pub const DIES: u32 = 0x4000;
/// The player does not go on by himself.
pub const ENDS: u32 = 0x8000;

/// Bits in the words of a state.
pub const IS_DEAD: u32 = 0x200;
/// It has left its body and wants back to it: no trade, shop, talk, pet or item for it.
pub const OUT_OF_BODY: u32 = 0x20_0000;
/// It cannot pick anything up (`0x914c90`).
pub const NO_HANDS: u32 = OUT_OF_BODY | 0x40;
/// In word 5: something catches the blows for it.
pub const GUARDED: u32 = 0x2_0000;
/// In word 5: it plays dead, and nobody sees how much life it has.
pub const FEIGNS: u32 = 0x10_0000;

/// How somebody must do nothing: turned to stone, asleep, frozen and so on.
fn helpless(words: &[u32; 12]) -> bool {
    words[0] & 0x20_01CE != 0 || words[1] & 0x100 != 0 || words[6] & 0x40 != 0
}

/// Bows, guns and what is thrown.
pub fn ranged(weapon: u32) -> bool {
    matches!(weapon, 10..=13 | 20 | 21 | 27 | 31)
}

/// A skill that moves behind its target.
pub const DECEPTION: u16 = 2133;

/// What someone does after a skill that goes on with a looped clip (`0x8c1a80`).
pub fn goes_on(skill: u16) -> Option<usize> {
    match skill {
        // They rest there.
        713 | 715 | 2221 | 3402 => Some(SIT),
        // They play dead, or read a scroll.
        2391 | 9056 | 9229 => Some(STAND),
        DECEPTION => Some(USE),
        _ => None,
    }
}

/// `motion_info.csv`: a motion only gives way to one with the same number or a lower one.
/// TODO: columns of the table that are not in here count as 3, though 0 for those above 79; add them when one is used.
pub fn rank(code: usize) -> u8 {
    match code {
        FALL | DEAD | 42 => 0,
        6..=11 | 21 | 26..=30 | 36..=38 | 40 | 41 | 43..=46 => 1,
        HURT | RISE => 2,
        _ => 3,
    }
}

/// How fast a blow is (`0x902540`), for the time that the server gives it.
pub fn swing_rate(delay: i32) -> f32 {
    2000.0 / delay.clamp(1, 2000) as f32 * 1.5
}

/// One hit that waits for the attacker to strike.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blow {
    pub kind: i8,
    pub hit: Hit,
    /// Milliseconds.
    pub delay: i32,
    /// Which one of several in a row.
    pub nth: usize,
}

/// What a skill did, which waits for the caster to use it.
#[derive(Debug, Clone, PartialEq)]
pub struct Work {
    pub skill: (u16, u8),
    pub target: Option<u32>,
    pub cell: (u8, u8),
    pub hits: Vec<Hit>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Swing {
    #[default]
    None,
    Raised,
    /// It has struck, and the clip goes on.
    Struck,
}

/// `+0x123e4` of an actor in the client.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum State {
    #[default]
    Free,
    /// The player chooses whom or what a skill is for.
    Chooses,
    /// The server is asked.
    Asks,
    Casts,
    /// The clip of a skill or an item runs.
    Uses,
}

/// What is being cast.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Casting {
    pub skill: (u16, u8),
    /// Milliseconds.
    pub elapsed: f32,
    pub total: f32,
    /// Others see how far it is.
    pub shown: bool,
    /// Goes on with this one, if it is not the usual one.
    pub motion: Option<&'static str>,
}

/// Everyone in a map can get into a fight.
#[derive(Default)]
pub struct Fighter {
    pub ready: bool,
    pub words: [u32; 12],
    pub tints: Tints,
    /// HP, MP, SP and EP, and how much there can be.
    pub points: [u64; 4],
    pub most: [u64; 4],
    pub blows: VecDeque<Blow>,
    pub works: VecDeque<Work>,
    pub swing: Swing,
    pub state: State,
    pub casting: Option<Casting>,
    /// The clip came to where it hits, since the last frame.
    pub struck: bool,
    /// How often it came to where something is flung.
    pub flings: usize,
    /// What it does goes on until it has come to where a skill moves it (`+0x12454`).
    pub slides: bool,
    /// Whom the last blow is for.
    pub victim: Option<u32>,
    /// The clips of a fight are wanted.
    pub engaged: bool,
    /// It fades away after it has fallen.
    pub fades: bool,
    /// Does not turn to whom it attacks.
    pub stiff: bool,
    /// `monster.csv` column 8; a state can do the same.
    pub undead: bool,
    /// No bar shows how much is left of it.
    pub barless: bool,
    /// Cannot be clicked. A guess from the name of the mark, `_NOTOUCH`.
    pub aloof: bool,
}

impl Fighter {
    pub fn dead(&self) -> bool {
        self.words[0] & IS_DEAD != 0
    }

    /// Nothing else can be done until the clip ends.
    pub fn holds(&self) -> bool {
        self.swing != Swing::None || self.state == State::Uses
    }

    /// Whoever hides is not drawn at all, not even for itself (`0x8f8fb0`, `0x508dc0`).
    pub fn unseen(&self) -> bool {
        self.words[1] & 0x20 != 0
    }

    /// How somebody stands who does nothing else (`0x903190`).
    pub fn stands(&self) -> usize {
        match () {
            _ if self.words[5] & 4 != 0 => 47,
            _ if self.words[8] & 0x8000 != 0 => 64,
            _ if self.ready || self.words[1] & 0x8_0000 != 0 => READY,
            _ => STAND,
        }
    }

    /// How much of a bar is full.
    pub fn share(&self, of: usize) -> f32 {
        let feigns = of == 0 && self.words[5] & FEIGNS != 0;
        match self.most[of] {
            0 => 0.0,
            _ if feigns => 0.0,
            most => (self.points[of] as f32 / most as f32).min(1.0),
        }
    }

    /// Whether several hits, or the way it attacks, let the next one start at once (`0x9005fb`).
    pub fn hurries(&self, weapon: u32) -> bool {
        self.blows.len() > 1
            || ranged(weapon)
            || self.words[1] & 0x1F0_0000 != 0
            || self.words[6] & 0x3_C000 != 0
    }
}

/// Sparks of a blow by kind of weapon (`0xb63b80`), on others and on the player.
pub fn spark(weapon: u32, me: bool) -> Option<u32> {
    match (me, weapon) {
        (true, 21) | (_, 22 | 23 | 28..) => None,
        (true, _) => Some(8019),
        (_, 1 | 2 | 4 | 25) => Some(8038),
        (_, 3 | 8 | 26) => Some(8039),
        (_, 10 | 11 | 20 | 27) => Some(8040),
        _ => Some(8005),
    }
}

/// What the player wants a target for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    /// Number and level.
    Skill(u16, u8),
    /// An item in the bag.
    Item(u32),
}

/// What waits until the player has arrived (`0x9603348`).
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub enum Order {
    #[default]
    None,
    Attack(u32),
    OnActor(Wish, u32),
    OnCell(Wish, (i32, i32)),
    /// To an NPC.
    Talk(u32),
    /// An item on the ground.
    Take(u32),
    /// To a golem.
    Golem(u32),
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Aim {
    #[default]
    None,
    /// At whom.
    Asked(u32),
    Ready(u32),
}

/// Whom the player fights.
#[derive(Default)]
pub struct Hunt {
    pub target: Option<u32>,
    pub order: Order,
    /// It attacks again and again.
    pub lock: bool,
    /// The server has not said yet what the last blow did.
    pub waiting: bool,
    /// Who was attacked last.
    pub last: Option<u32>,
    pub aim: Aim,
    /// What the player has to choose a target for, and whether that is a cell.
    pub choosing: Option<(Wish, bool)>,
    /// A skill that comes as soon as the player is free.
    pub next: Option<(u16, u8)>,
    /// Until the player is asked where to go, after death.
    pub died: Option<f32>,
    /// The left button is down since a click on somebody.
    pub held: bool,
    /// Where the right button went down, and that it did so since the last frame.
    pub right_at: (i32, i32),
    pub lowers: bool,
    /// The player knows already that the load is too heavy.
    pub told: bool,
    /// The last click on somebody, and for how long another one counts as the second.
    pub clicked: Option<(u32, f32)>,
    /// Option `TargetLock`: 0 every click, 1 a second one, 2 no click makes it go on by itself.
    pub lock_by: i32,
    /// Option `HybridType`: skills that are for oneself or an actor ask for whom.
    pub choosy: bool,
    /// The target went somewhere else.
    pub moved: bool,
    /// Counts up for the numbers that the server wants to differ from the ones before.
    pub count: u16,
}

impl Hunt {
    /// Every packet has another one. The client takes `rand`.
    pub fn random(&mut self) -> u16 {
        self.count = self.count.wrapping_add(7919);
        self.count
    }
}

/// `busy`: a talk.
pub fn may_attack(own: &Fighter, hunt: &Hunt, busy: bool) -> bool {
    !own.dead()
        && hunt.aim == Aim::None
        && !hunt.waiting
        && own.swing == Swing::None
        && !matches!(own.state, State::Casts | State::Uses)
        && !busy
        && !helpless(&own.words)
}

pub fn may_use(own: &Fighter, hunt: &Hunt, busy: bool) -> bool {
    !own.dead()
        && hunt.aim == Aim::None
        && !hunt.waiting
        && own.swing == Swing::None
        && matches!(own.state, State::Free | State::Chooses)
        && !busy
        && !helpless(&own.words)
        && own.words[5] & 2 == 0
}

/// Whether a skill with these flags, or an item, can be for somebody (`0x8e4270`, `0x8e5020`).
/// `ours`: the player, or one of the party.
pub fn suits(flags: Option<u32>, ours: bool, stands: Stands, somebody: &Fighter) -> bool {
    // An item is for friend and foe.
    let flags = flags.unwrap_or(0x50);
    let wants = |bit: u32| flags & bit != 0;
    let undead = somebody.undead || somebody.words[1] & 0x40 != 0;
    let whose = match (stands, somebody.dead()) {
        (Stands::Enemy, true) => return false,
        (Stands::Enemy, false) => wants(0x10),
        (Stands::Friend, true) => wants(0x200),
        (Stands::Friend, false) => wants(0x40),
        (Stands::Neither, _) => false,
    };
    whose || ours && wants(8) || undead && wants(0x80)
}

/// Whether both differ by no more than `range`.
pub fn within(a: (i32, i32), b: (i32, i32), range: i32) -> bool {
    (a.0 - b.0).abs() <= range && (a.1 - b.1).abs() <= range
}

/// Whether one can walk straight from one cell to the other. `whole`: the last cell counts too.
pub fn sees(map: &Map, from: (i32, i32), to: (i32, i32), whole: bool) -> bool {
    let (mut x, mut y) = from;
    let (dx, dy) = ((to.0 - x).abs(), (to.1 - y).abs());
    let step = |from: i32, to: i32| if from < to { 1 } else { -1 };
    let (sx, sy) = (step(x, to.0), step(y, to.1));
    let steep = dx < dy;
    let (long, short) = if steep { (dy, dx) } else { (dx, dy) };
    let mut error = -long;
    for _ in 0..=long {
        if !whole && (x, y) == to {
            return true;
        }
        if !map.stand((x, y), true) {
            return false;
        }
        error += 2 * short;
        let aside = error >= 0;
        if aside {
            error -= 2 * long;
        }
        x += if !steep || aside { sx } else { 0 };
        y += if steep || aside { sy } else { 0 };
    }
    true
}

/// The nearest cell from which `to` is in range, if one can walk there straight. Of several the last one.
pub fn approach(map: &Map, from: (i32, i32), to: (i32, i32), range: i32) -> Option<(i32, i32)> {
    let mut best = None;
    for x in to.0 - range..=to.0 + range {
        for y in to.1 - range..=to.1 + range {
            let away = (x - from.0).pow(2) + (y - from.1).pow(2);
            if best.is_none_or(|(least, _)| away <= least) && sees(map, from, (x, y), true) {
                best = Some((away, (x, y)));
            }
        }
    }
    best.map(|(_, cell)| cell)
}

/// How far a skill reaches with a weapon that reaches `weapon` cells (`0x91a390`, `0x91a0b0`).
pub fn reach(skill: &ssp::Skill, weapon: u8, ground: bool) -> i32 {
    let range = i32::from(skill.range);
    let shield = skill.weapons & 0x100 != 0 && !ground;
    match skill.weapons != 0 && !shield {
        true => range.max(weapon.into()),
        false => range,
    }
}

/// From where a skill with these flags goes to `target`: some always have the same direction (`0x8b0b80`, `0x8b1d00`).
/// TODO: corners of slanting fences are filled on the usual side; the client has four ways, for its one such skill.
pub fn origin(flags: u32, from: (i32, i32), target: (i32, i32)) -> (i32, i32) {
    const WAYS: [(i32, i32); 8] = [
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
        (1, 0),
        (1, 1),
    ];
    let way = WAYS.get((flags >> 16).trailing_zeros() as usize);
    way.map_or(from, |(x, y)| (target.0 - x, target.1 - y))
}

/// The cells that a skill hits around `target`, for a caster at `from` (`0x8b0420`).
pub fn area((shape, size): (u8, u8), from: (i32, i32), target: (i32, i32)) -> Vec<(i32, i32)> {
    let (s, (tx, ty), (cx, cy)) = (i32::from(size), target, from);
    let (dx, dy) = (tx - cx, ty - cy);
    // On the own cell it goes to the east.
    let (sx, sy) = match (dx.signum(), dy.signum()) {
        (0, 0) => (1, 0),
        signs => signs,
    };
    let (along_x, along_y) = (
        dx.abs() > dy.abs() || (dx, dy) == (0, 0),
        dx.abs() < dy.abs(),
    );
    let square = |r: i32| (-r..=r).flat_map(move |x| (-r..=r).map(move |y| (tx + x, ty + y)));
    match shape {
        2 => {
            let first = |t: i32| if s % 2 == 0 { t + 1 - s / 2 } else { t - s / 2 };
            let (x, y) = (first(tx), first(ty));
            (x..x + s)
                .flat_map(|x| (y..y + s).map(move |y| (x, y)))
                .collect()
        }
        3 if along_y => (tx - s..=tx + s).map(|x| (x, ty)).collect(),
        3 if along_x => (ty - s..=ty + s).map(|y| (tx, y)).collect(),
        3 => (-s..=s)
            .flat_map(|i| {
                let (x, y) = (tx + i * sx, ty - i * sy);
                // The corners between two cells are filled.
                [(x, y), (x + sx, y)]
            })
            .collect(),
        4 if along_x => (0..s)
            .flat_map(|i| (ty - i..=ty + i).map(move |y| (tx + i * sx, y)))
            .collect(),
        4 if along_y => (0..s)
            .flat_map(|i| (tx - i..=tx + i).map(move |x| (x, ty + i * sy)))
            .collect(),
        4 => (0..s)
            .flat_map(|i| (0..s - i).map(move |j| (tx + i * sx, ty + j * sy)))
            .collect(),
        5 => {
            let steps = dx.abs().max(dy.abs()).max(1);
            (0..=steps)
                .map(|i| {
                    let part = |c: i32, d: i32| c + (2 * i * d + steps * d.signum()) / (2 * steps);
                    (part(cx, dx), part(cy, dy))
                })
                .collect()
        }
        6 | 7 => {
            let r = s - 1;
            let ring = i32::from(shape) - 5;
            square(r)
                .filter(|(x, y)| (x - tx).abs().max((y - ty).abs()) > r - ring)
                .collect()
        }
        8 => square(s - 1)
            .filter(|(x, y)| (x - tx).abs() + (y - ty).abs() < s)
            .collect(),
        9 | 10 => {
            let first = i32::from(shape) - 9;
            let beam = (first..first + s).flat_map(|i| {
                let (x, y) = (cx + i * sx, cy + i * sy);
                match (along_x, along_y) {
                    (true, _) => [(x, cy), (x, cy - 1), (x, cy + 1)],
                    (_, true) => [(cx, y), (cx - 1, y), (cx + 1, y)],
                    _ => [(x, y), (x - sx, y), (x, y - sy)],
                }
            });
            beam.collect()
        }
        // `0x8b0b80`: a strip that begins behind the target.
        11 if (dx, dy) == (0, 0) => Vec::new(),
        11 if along_x || along_y => (-1..=s)
            .flat_map(|i| (-1..=1).map(move |j| (i, j)))
            .map(|(i, j)| match along_x {
                true => (tx + i * sx, ty + j),
                false => (tx + j, ty + i * sy),
            })
            .collect(),
        11 => (0..=s)
            .flat_map(|i| {
                let (x, y) = (tx + i * sx, ty + i * sy);
                let cells = [(x, y), (x - sx, y), (x, y - sy)];
                let more = match i {
                    0 => [(x - sx, y - sy); 2],
                    _ => [(x - 2 * sx, y), (x, y - 2 * sy)],
                };
                cells.into_iter().chain(more)
            })
            .collect(),
        _ => vec![target],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenery::Land;
    use std::path::Path;

    #[test]
    fn some_skills_go_on() {
        let codes = [713, 2391, DECEPTION, 2184].map(goes_on);
        assert_eq!(codes, [Some(SIT), Some(STAND), Some(USE), None]);
    }

    #[test]
    fn walls_stand_in_the_way() {
        let map = Land::load(Path::new("../../data"), 10_023_000).unwrap().map;
        // Below a stretch of wall.
        let stand = |x, y| map.stand((x, y), true);
        let mut cells = (20..200).flat_map(|x| (20..200).map(move |y| (x, y)));
        let gap = |&(x, y): &(i32, i32)| stand(x, y) && !stand(x, y + 1);
        let (x, y) = cells.find(gap).unwrap();
        assert!(!sees(&map, (x, y), (x, y + 2), false));
        // The last cell does not count, but one cannot walk there.
        assert!(sees(&map, (x, y), (x, y + 1), false));
        assert!(!sees(&map, (x, y), (x, y + 1), true));
        assert!(approach(&map, (x, y), (x, y), 0) == Some((x, y)));

        let (from, to) = ((139, 136), (135, 136));
        let near = approach(&map, from, to, 2).unwrap();
        assert!(within(near, to, 2) && !within(from, to, 2));
        assert!(sees(&map, from, near, true));
    }

    #[test]
    fn who_may_do_what() {
        let (mut own, mut hunt) = (Fighter::default(), Hunt::default());
        assert!(may_attack(&own, &hunt, false) && !may_attack(&own, &hunt, true));
        hunt.waiting = true;
        assert!(!may_attack(&own, &hunt, false) && !may_use(&own, &hunt, false));
        hunt.waiting = false;
        own.words[0] = 8;
        assert!(!may_attack(&own, &hunt, false));
        own.words = [0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0];
        assert!(may_attack(&own, &hunt, false) && !may_use(&own, &hunt, false));
        own.words = [0; 12];
        own.state = State::Asks;
        assert!(may_attack(&own, &hunt, false) && !may_use(&own, &hunt, false));
        assert_ne!(hunt.random(), hunt.random());
    }

    #[test]
    fn whom_a_skill_is_for() {
        let skills = std::fs::read("../../data/effect/effect.ssp").unwrap();
        let skills = ssp::parse_skills(&skills);
        let [bolt, heal, raise] = [3001, 3054, 3055].map(|id| Some(skills[&(id, 1)].flags));
        let (alive, mut dead, mut undead) =
            (Fighter::default(), Fighter::default(), Fighter::default());
        dead.words[0] = IS_DEAD;
        undead.words[1] = 0x40;
        // Energy Bolt is for monsters that live, and not for oneself.
        assert!(
            suits(bolt, false, Stands::Enemy, &alive) && !suits(bolt, false, Stands::Enemy, &dead)
        );
        assert!(
            !suits(bolt, true, Stands::Friend, &alive)
                && !suits(bolt, false, Stands::Friend, &alive)
        );
        // Heal is for characters, and hurts the undead.
        assert!(
            suits(heal, true, Stands::Friend, &alive) && suits(heal, false, Stands::Friend, &alive)
        );
        assert!(
            suits(heal, false, Stands::Enemy, &undead)
                && !suits(heal, false, Stands::Enemy, &alive)
        );
        assert!(
            suits(raise, false, Stands::Friend, &dead)
                && !suits(raise, false, Stands::Friend, &alive)
        );
        assert!(!suits(bolt, false, Stands::Neither, &alive));
        assert!(
            suits(None, true, Stands::Friend, &alive) && suits(None, false, Stands::Enemy, &alive)
        );
    }

    #[test]
    fn hits_give_way() {
        // A hit shows on whoever stands, and never on whoever strikes or has fallen.
        assert!(rank(HURT) <= rank(READY) && rank(HURT) <= rank(STAND));
        assert!(rank(HURT) > rank(SWINGS[0]) && rank(HURT) > rank(DEAD));
        assert_eq!([3000, 1500, 1000].map(swing_rate), [1.5, 2.0, 3.0]);
        assert_eq!((spark(0, false), spark(1, true)), (Some(8005), Some(8019)));
        assert_eq!((spark(23, false), spark(3, false)), (None, Some(8039)));
    }

    #[test]
    fn shapes_on_the_ground() {
        let sorted = |mut cells: Vec<(i32, i32)>| {
            cells.sort_unstable();
            cells.dedup();
            cells
        };
        let at = |shape, size, to| sorted(area((shape, size), (10, 10), to));
        assert_eq!(at(1, 0, (12, 10)), [(12, 10)]);
        let odd = at(2, 3, (20, 20));
        assert_eq!((odd.len(), odd[0], odd[8]), (9, (19, 19), (21, 21)));
        assert_eq!(at(2, 2, (20, 20)), [(20, 20), (20, 21), (21, 20), (21, 21)]);
        assert_eq!(at(3, 1, (10, 15)), [(9, 15), (10, 15), (11, 15)]);
        let cone = [(13, 10), (14, 9), (14, 10), (14, 11)];
        assert_eq!(at(4, 2, (13, 10)), cone);
        assert_eq!(at(5, 0, (12, 12)), [(10, 10), (11, 11), (12, 12)]);
        assert_eq!(at(6, 2, (20, 20)).len(), 8);
        assert_eq!(at(8, 2, (20, 20)).len(), 5);
        assert_eq!(at(9, 1, (13, 10)), [(10, 9), (10, 10), (10, 11)]);
        assert_eq!(at(10, 1, (13, 10)), [(11, 9), (11, 10), (11, 11)]);
        // As the drawings of the trace: rows from the top.
        let wave = |to: (i32, i32)| {
            let cells = at(11, 3, to);
            let row = |y| {
                (-3..=3)
                    .map(|x| cells.contains(&(to.0 + x, to.1 + y)))
                    .collect::<Vec<_>>()
            };
            let rows = (-3..=3)
                .map(row)
                .map(|r| r.iter().filter(|&&on| on).count());
            (cells.len(), rows.collect::<Vec<_>>())
        };
        assert_eq!(wave((10, 15)), (15, vec![0, 0, 3, 3, 3, 3, 3]));
        assert_eq!(wave((15, 5)), (19, vec![3, 4, 5, 4, 3, 0, 0]));
        assert!(at(11, 3, (10, 10)).is_empty());
        assert_eq!(origin(1 << 22, (0, 0), (5, 5)), (4, 5));
        assert_eq!(origin(0xFFFF, (0, 0), (5, 5)), (0, 0));
    }
}
