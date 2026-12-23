//! What there is to know about a skill, by the right button.
//!
//! From eco.exe: opening `0x68a950` and `0x7dabe0`, the window `0x7dbc30`, its texts `0x7ddc60`, drawing `0x7dc7d0`, the skill that
//! another one stands for `0x88f5b0`.
//!
//! Not here: the wide window (`0x7daa70`) for the skills of `another_skillinfo.csv`, and deleting a skill, which the window of the
//! original offers but never shows a button for.

use crate::actor::Loader;
use crate::hud::wrap;
use crate::info::Texts;
use crate::skills::{Icons, Learnt};
use crate::text::{BROWN, DARK_BROWN, SMALL};
use crate::ui::{
    Art, At, CLOSE, Control, Desktop, Font, Kind, Painter, Sheet, Slot, Sprite, Window, caption,
    text,
};
use eco_assets::ssp::{Skill, Skills};

pub const SKILL: u16 = 0xED8;
const SCROLL: u16 = 1;
const SIZE: (i32, i32) = (229, 291);
const LINES: usize = 5;
/// It is what the weapon makes of it.
const JOKER: u16 = 0xA06;

/// All weapons for the hand, instead of their names.
const SHORT: u32 = 0x383E;
const WEAPONS: [(u32, &str); 28] = [
    (SHORT, "SHORTWEAPON"),
    (0x2, "SWORD"),
    (0x4, "SSWORD"),
    (0x8, "MACE"),
    (0x10, "AXE"),
    (0x20, "SPEAR"),
    (0x40, "THROW"),
    (0x80, "BOW"),
    (0x100, "SHIELD"),
    (0xC200, "GUN"),
    (0x400, "BAG"),
    (0x800, "CLAW"),
    (0x1000, "RAPIER"),
    (0x2000, "KNUCKLE"),
    (0x3_0000, "INSTRUMENT"),
    (0x4_0000, "ROPE"),
    (0x8_0000, "CARD"),
    (0x10_0000, "EMPTY"),
    (0x20_0000, "BOOK"),
    (0x40_0000, "STAFF"),
    (0x80_0000, "BLOW"),
    (0x100_0000, "SLASH"),
    (0x200_0000, "STAB"),
    (0x400_0000, "LONGRANGE"),
    (0x800_0000, "TWOHANDSWORD"),
    (0x1000_0000, "TWOHANDMACE"),
    (0x2000_0000, "TWOHANDAXE"),
    (0x4000_0000, "TWOHANDSPEAR"),
];

#[derive(Default)]
pub struct SkillInfo {
    shown: Option<(u16, u8)>,
}

/// Which skill the one that changes with the weapon is now. `kind`: of the weapon.
fn stands_for(kind: u32, two_handed: bool) -> u16 {
    match kind {
        0 => 0xA00,
        2 | 6 | 7 | 8 if two_handed => 0xA03,
        1..=4 | 6..=8 | 0xE | 0xF | 0x13 => 0xA01,
        9 | 0x10 | 0x11 => 0xA04,
        0xA..=0xD | 0x14 | 0x15 => 0xA02,
        _ => 0,
    }
}

fn weapons(mut bits: u32, texts: &Texts) -> String {
    let get = |name: &str| texts.get(&format!("GAME_SKILL_INFO_W_{name}"));
    if bits == 0 {
        return get("NONE").to_owned();
    }
    let mut names = String::new();
    for (bit, name) in WEAPONS {
        let there = if bit == SHORT {
            bits & bit == bit
        } else {
            bits & bit != 0
        };
        if there {
            bits &= !bit;
            names += get(name);
            names += get("SEP");
        }
    }
    names
}

fn target(skill: &Skill, texts: &Texts) -> Option<String> {
    if !skill.active {
        return Some(texts.get("GAME_SKILL_INFO_PASSIVE").to_owned());
    }
    let to = ["", "SELF", "ONE", "HYBRID", "COORD"].get(usize::from(skill.target))?;
    let key = format!("GAME_SKILL_TGT_{to}_{}", skill.area.0);
    (skill.area.0 <= 11).then(|| texts.get(&key).to_owned())
}

impl SkillInfo {
    /// `weapon`: its kind, and whether both hands hold it.
    pub fn show(
        &mut self,
        (id, level): (u16, u8),
        weapon: (u32, bool),
        desktop: &mut Desktop,
        texts: &Texts,
    ) {
        let id = match id {
            JOKER => stands_for(weapon.0, weapon.1),
            _ => id,
        };
        self.shown = Some((id, level.max(1)));
        if let Some(window) = desktop.window(SKILL) {
            window.controls.clear();
            return desktop.show(SKILL);
        }
        let ((x, y), (w, h)) = (desktop.cursor, desktop.size);
        desktop.open(Window {
            id: SKILL,
            at: (x.min(w - SIZE.0 - 8).max(8), y.min(h - SIZE.1 - 8).max(8)),
            size: SIZE,
            title: Some(texts.get("GAME_SKILL_INFO_TITLE").to_owned()),
            ..Default::default()
        });
    }

    #[expect(clippy::too_many_arguments)]
    pub fn prepare(
        &self,
        desktop: &mut Desktop,
        skills: &Skills,
        learnt: &Learnt,
        icons: &mut Icons,
        texts: &Texts,
        loader: &Loader,
        painter: &Painter,
    ) {
        let (Some(shown), Some(window)) = (self.shown, desktop.window(SKILL)) else {
            return;
        };
        let Some(skill) = skills.get(&shown) else {
            return desktop.close(SKILL);
        };
        let mut art = Vec::new();
        let label = |[u, v, w]: [i32; 3], at| Art::Sprite(Sprite(Sheet::Part14, [u, v, w, 12]), at);
        let small = |(x, y), line: String| {
            let place = [x, y, 0, 0];
            text(painter, place, Font::Small, line, BROWN, At::Left)
        };
        let mut pair = |picture, at, value: Option<String>, to| {
            if let Some(value) = value {
                art.extend([label(picture, at), small(to, value)]);
            }
        };
        let cost = |i: usize| (skill.costs[i] != 0).then(|| skill.costs[i].to_string());
        let [level, job] = learnt
            .needs(shown.0)
            .map(|n| (n > 1).then(|| n.to_string()));
        pair([0, 24, 48], (9, 64), cost(0), (63, 59));
        pair([48, 24, 48], (106, 64), cost(1), (154, 59));
        pair([0, 235, 36], (9, 81), cost(2), (63, 76));
        pair([96, 24, 48], (9, 98), target(skill, texts), (63, 93));
        let range = (skill.range >= 0).then(|| skill.range.to_string());
        pair([144, 24, 48], (9, 115), range, (63, 110));
        let hands = Some(weapons(skill.weapons, texts));
        pair([192, 24, 48], (9, 132), hands, (63, 127));
        pair([0, 36, 48], (106, 132), level, (154, 127));
        pair([48, 36, 54], (9, 149), job, (73, 144));

        let get = |name: &str| texts.get(&format!("GAME_SKILL_INFO_{name}"));
        let mut state = Vec::new();
        for (flag, name) in [(0x800, "NOT_TRANCER"), (0x1000, "NOT_USE_HOST")] {
            state.extend((skill.flags & flag != 0).then(|| get(name)));
        }
        art.push(small((5, 161), state.join(get("W_SEP"))));
        for (n, (name, x)) in [("KWARCOND", 86), ("KWARTRANSCOND", 122)]
            .into_iter()
            .enumerate()
        {
            let y = 178 + 17 * n as i32;
            if skill.wars[n] != 0 {
                let (what, whom) = (get(name), get(&format!("KWARCOND_{}", skill.wars[n])));
                // Written in another colour, but seen as this one.
                let place = [5, y, 72, 12];
                art.push(text(
                    painter,
                    place,
                    Font::Small,
                    what,
                    DARK_BROWN,
                    At::Left,
                ));
                art.push(small((x, y), whom.to_owned()));
            }
        }

        let name = wrap(&skill.name, 179 - 52, &painter.text);
        for (i, line) in name.into_iter().take(2).enumerate() {
            let at = (52, 27 + painter.text.line() * i as i32);
            art.push(Art::Text(Font::Usual, at, line, BROWN, false));
        }
        art.push(Art::Light([7, 217, 207, 286]));
        let about = skill.text.replace("$R", "\n").replace("$r", "\n");
        let lines = wrap(&about, 200, &painter.small);
        let first = window
            .scrolled(SCROLL)
            .min(lines.len().saturating_sub(LINES));
        for (i, line) in lines.iter().skip(first).take(LINES).enumerate() {
            art.push(small((7, 217 + SMALL * i as i32), line.clone()));
        }
        window.art = art;
        let picture = icons.get(skill, loader);
        window.refill(vec![
            Control {
                id: 0,
                rect: [9, 24, 41, 56],
                kind: Kind::Slot(Slot {
                    picture: picture.map(|(id, size)| (id, size, 0xFFFF_FFFF)),
                    ..Default::default()
                }),
            },
            Control {
                id: SCROLL,
                rect: [210, 217, 226, 286],
                kind: Kind::Scroll {
                    rows: lines.len(),
                    view: LINES,
                    first,
                },
            },
            caption(CLOSE, SIZE.0, 0, false),
        ]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn words_about_a_skill() {
        let data = Path::new("../../data");
        let texts = Texts::open(data).unwrap();
        assert_eq!(weapons(0, &texts), "None");
        assert_eq!(weapons(0x6, &texts), "Sword Short Sword ");
        assert_eq!(weapons(SHORT | 0x80, &texts), "Basic Weapon Bow ");
        assert_eq!(weapons(0x4000, &texts), "Gun ");
        let ssp = std::fs::read(data.join("effect/effect.ssp")).unwrap();
        let mut skill = eco_assets::ssp::parse_skills(&ssp)[&(3001, 1)].clone();
        assert_eq!(target(&skill, &texts).as_deref(), Some("On target"));
        skill.target = 5;
        assert_eq!(target(&skill, &texts), None);
        skill.active = false;
        assert_eq!(target(&skill, &texts).as_deref(), Some("Passive"));
        let of = |kind, two| stands_for(kind, two);
        assert_eq!(
            [of(0, false), of(2, true), of(2, false)],
            [0xA00, 0xA03, 0xA01]
        );
        assert_eq!([of(1, true), of(9, false), of(5, false)], [0xA01, 0xA04, 0]);
    }
}
