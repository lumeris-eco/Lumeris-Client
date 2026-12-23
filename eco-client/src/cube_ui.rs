//! What there is to know about a cube, by the right button.
//!
//! From eco.exe: `CActCubeInfoWnd` `0x63c730`, its parts `0x63caf0`, its rows `0x63d8e0`, its name `0x63d2c0`.

use crate::hud::wrap;
use crate::info::Texts;
use crate::item_info::category;
use crate::look::{VOLUME, WEIGHT};
use crate::partners::Cube;
use crate::stock::{self, Deed, Shelf};
use crate::text::{BROWN, DARK_BROWN, Text};
use crate::ui::{
    Art, CLOSE, Control, Desktop, Font, Kind, OK, Painter, Sheet, Sprite, Window, question,
};
use eco_assets::ssp::{Skill, Skills};
use eco_protocol::item::{IDENTIFIED, Item};
use eco_protocol::partner;

pub const CUBE: u16 = 0x27BF;
/// Two questions before a cube is forgotten.
pub const SURE: u16 = 0x27B2;
pub const REALLY: u16 = 0x27B3;
const TAB: u16 = 0x40;
const SCROLL: u16 = 0x50;
const FORGET: u16 = 0x60;

const SIZE: (i32, i32) = (343, 350);
/// `0xffc0c0c0` is drawn as this (`0x9924b0`).
const LABEL: u32 = DARK_BROWN;
const VIEW: usize = 4;

#[derive(Default)]
pub struct CubeInfo {
    /// The cube, and the item if it is not one that the partner knows.
    shown: u32,
    item: Option<Item>,
    skill: bool,
}

type Row = (String, String);

/// `known`: of the partner; its item has neither weight nor name.
fn rows(cube: &Cube, item: Option<&Item>, shelf: &Shelf) -> Vec<Row> {
    let (texts, book) = (shelf.texts, &shelf.tables.pets);
    let get = |name: &str| texts.get(name).to_owned();
    if item.is_some_and(|i| i.flags & IDENTIFIED == 0) {
        return vec![(get("GAME_ITEM_UNJUDGE"), String::new())];
    }
    let kind = shelf.tables.items.get(&cube.item);
    let kind = kind.map_or(String::new(), |row| get(&category(row.kind())));
    let mut rows = vec![
        (get("GAME_ITEM_HAS_JUDGED"), String::new()),
        (get("GAME_ITEM_KINDTYPE"), kind),
        (
            get("GAME_ACTCUBEINFOWND_ACTTYPE"),
            get(&format!("GAME_ACTCUBEINFOWND_ACTTYPE{}", cube.kind)),
        ),
    ];
    if cube.kinds == 0 {
        let name = book.system(cube.system).0.to_owned();
        rows.push((get("GAME_ITEM_PARTNER_PETTYPE1"), name));
    } else {
        let kinds = (0..10).filter(|i| cube.kinds >> i & 1 != 0);
        let kinds = kinds.map(|i| get(&format!("GAME_ITEM_PARTNER_KIND_STR_{i}")));
        rows.push((get("GAME_ITEM_PARTNER_KIND"), kinds.collect()));
    }
    if let Some(rank) = cube.rank.checked_sub(1) {
        let line = get(&format!("GAME_ITEM_PARTNER_FOOD_RANK{}", rank / 10));
        let line = line.replace("%d", &(rank % 10 + 1).to_string());
        rows.push((get("GAME_ITEM_EQUIP_PRANK"), line));
    }
    let trust = get(&format!("GAME_ACTCUBEINFOWND_EQUIP_TRUST{}", cube.trust));
    rows.push((get("GAME_ACTCUBEINFOWND_EQUIP_TRUST"), trust));
    if matches!(cube.reborn, 1 | 2) {
        let state = get(&format!("GAME_ITEM_CHRONICLE{}", cube.reborn));
        rows.push((get("GAME_ACTCUBEINFOWND_EQUIP_STATE"), state));
    }
    rows
}

fn aim(skill: &Skill, texts: &Texts) -> Vec<Row> {
    let get = |name: &str| texts.get(name).to_owned();
    let mut rows = Vec::new();
    let label = get("GAME_ACTCUBEINFOWND_SKILL_TARGET");
    let kinds = ["SELF", "ONE", "HYBRID", "COORD"];
    if !skill.active {
        rows.push((label, get("GAME_SKILL_INFO_PASSIVE")));
    } else if skill.area.0 <= 11 && skill.target <= 4 {
        let kind = usize::from(skill.target).checked_sub(1).map(|i| kinds[i]);
        let kind = kind.map(|kind| get(&format!("GAME_SKILL_TGT_{kind}_{}", skill.area.0)));
        rows.push((label, kind.unwrap_or_default()));
    }
    if skill.range > 0 {
        let range = skill.range.to_string();
        rows.push((get("GAME_ACTCUBEINFOWND_SKILL_RANGE"), range));
    }
    rows
}

impl CubeInfo {
    /// Opened from the custom window, not from the bag.
    pub fn of_partner(&self) -> bool {
        self.item.is_none()
    }

    pub fn show(&mut self, cube: u32, item: Option<Item>, desktop: &mut Desktop, texts: &Texts) {
        (self.shown, self.item) = (cube, item);
        self.skill = false;
        if desktop.window(CUBE).is_some() {
            return;
        }
        let ((x, y), (w, h)) = (desktop.cursor, desktop.size);
        desktop.open(Window {
            id: CUBE,
            at: (x.min(w - SIZE.0 - 8).max(8), y.min(h - SIZE.1 - 8).max(8)),
            size: SIZE,
            title: Some(texts.get("GAME_ACTCUBEINFOWND_TITTLE").to_owned()),
            ..Default::default()
        });
    }

    pub fn command(
        &mut self,
        (window, control): (u16, u16),
        slot: u32,
        desktop: &mut Desktop,
        shelf: &Shelf,
        text: &Text,
    ) -> Option<Deed> {
        if window != CUBE {
            desktop.close(window);
        }
        let cube = shelf.tables.pets.cubes.get(&self.shown)?;
        let mut ask = |id, name: &str| {
            let line = shelf.texts.get(&format!("GAME_ACTCUBEINFOWND_{name}"));
            let line = line.replace("%s", &cube.name).replace("$r", "\n");
            desktop.open(question(id, &line, text, desktop.size));
        };
        match (window, control) {
            (CUBE, CLOSE) => desktop.close(CUBE),
            (CUBE, TAB) => self.skill = false,
            (CUBE, 0x41) => self.skill = true,
            (CUBE, FORGET) => ask(SURE, "CONFIRM"),
            (SURE, OK) => ask(REALLY, "AGAINCONFIRM"),
            (REALLY, OK) => {
                desktop.close(CUBE);
                return Some(Deed::Send(partner::forget(slot, self.shown as u16)));
            }
            _ => {}
        }
        None
    }

    pub fn prepare(
        &self,
        desktop: &mut Desktop,
        shelf: &mut Shelf,
        skills: &Skills,
        painter: &Painter,
    ) {
        let (tables, texts, small) = (shelf.tables, shelf.texts, &painter.small);
        let cube = tables.pets.cubes.get(&self.shown);
        let Some((window, cube)) = desktop.window(CUBE).zip(cube) else {
            return;
        };
        let write = |x: i32, y: i32, line: &str, color| {
            let shadow = color == LABEL;
            Art::Text(Font::Small, (x + 4, y + 4), line.to_owned(), color, shadow)
        };
        let row = tables.items.get(&cube.item);
        let known = self.item.is_none();
        let item = self.item.clone();
        let item = item.unwrap_or_else(|| stock::as_new(cube.item, tables));
        let (name, about) = match (known, row) {
            (false, Some(row)) => (stock::name(&item, tables, texts), row.about.clone()),
            _ => (cube.name.clone(), cube.about.clone()),
        };
        let (mut art, mut over) = (Vec::new(), Vec::new());
        let lines = wrap(&name, 281, small);
        let y = if lines.len() > 1 { 32 } else { 38 };
        for (line, y) in lines.into_iter().take(2).zip([y, y + 12]) {
            art.push(Art::Text(Font::Small, (52, y), line, BROWN, false));
        }

        let mut picture = shelf.slot(&item, false);
        (picture.item, picture.count, picture.tip) = (None, 0, String::new());
        picture.frame = Some(Sprite(Sheet::Frames, [104, 0, 36, 36]));
        let mut controls = vec![
            stock::cross(SIZE.0),
            Control {
                id: 0,
                rect: [13, 27, 47, 61],
                kind: Kind::Slot(picture),
            },
        ];
        let skill = skills.get(&(cube.skill as u16, 1));
        let skill = skill.filter(|_| matches!(cube.kind, 2 | 3));
        let tabs = if skill.is_some() { 2 } else { 1 };
        for i in 0..tabs {
            let v = if self.skill == (i == 1) { 21 } else { 2 };
            let at = [1 + 40 * i, 71, 40, 17];
            // The second one has its pictures elsewhere.
            let from = if i == 0 { (160, v) } else { (0, 57 + v) };
            let tab = Control::button(TAB + i as u16, at, Sheet::Tabs, from);
            controls.push(tab.looks([0; 5]));
            let tip = texts.get(&format!("GAME_ACTCUBEINFOWND_TAB{i}"));
            controls.push(Control {
                id: 0,
                rect: [at[0], at[1], at[0] + 40, 88],
                kind: Kind::Tip(tip.to_owned()),
            });
        }
        if known {
            let v = if cube.limit { 170 } else { 221 };
            let mut piece = |u, w, l, r| {
                let part = Sprite(Sheet::Buttons2, [u, v, w, 17]);
                art.push(Art::Stretch(part, [l, 62, r, 78]));
            };
            piece(0, 8, 274, 282);
            piece(8, 4, 282, 310);
            piece(58, 20, 310, 330);
            let line = texts.get("GAME_ACTCUBEINFOWND_LOST_BTN");
            let x = 302 - small.width(line) / 2;
            over.push(Art::Text(
                Font::Small,
                (x, 64),
                line.to_owned(),
                u32::MAX,
                false,
            ));
            controls.extend(cube.limit.then(|| Control {
                id: FORGET,
                rect: [274, 62, 330, 78],
                kind: Kind::Row {
                    icon: None,
                    text: String::new(),
                    more: false,
                },
            }));
        }
        let (top, shown) = match skill.filter(|_| self.skill) {
            Some(skill) => {
                let [mp, sp, _] = skill.costs;
                let cost = |name: &str, n: u16| {
                    let label = texts.get(&format!("GAME_ACTCUBEINFOWND_SKILL_USE_{name}"));
                    (n > 0).then(|| (label.to_owned(), n.to_string()))
                };
                ([cost("MP", mp), cost("SP", sp)], aim(skill, texts))
            }
            None => {
                let part = |name, column| {
                    let value = row.map_or(0, |r| r.column(column));
                    let value = if known { 0.0 } else { value as f32 * 0.1 };
                    Some((texts.get(name).to_owned(), format!("{value:.1}")))
                };
                let top = [part("GAME_WEIGHT", WEIGHT), part("GAME_CAPACITY", VOLUME)];
                (top, rows(cube, self.item.as_ref(), shelf))
            }
        };
        let value = if self.skill && skill.is_some() {
            96
        } else {
            166
        };
        for (x, row) in [16, 166].into_iter().zip(top) {
            if let Some((label, number)) = row {
                art.push(write(x, 102, &label, LABEL));
                art.push(write(x + 80, 102, &number, BROWN));
            }
        }
        for ((label, text), y) in shown.into_iter().zip((122..).step_by(20)) {
            // The first one says that it is identified.
            let color = if text.is_empty() { BROWN } else { LABEL };
            art.push(write(16, y, &label, color));
            art.push(write(value, y, &text, BROWN));
        }
        let hidden = item.flags & IDENTIFIED == 0 || value == 96;
        if !hidden {
            let lines = wrap(&about, 192, small);
            let first = window
                .scrolled(SCROLL)
                .min(lines.len().saturating_sub(VIEW));
            for (line, y) in lines.iter().skip(first).take(VIEW).zip((284..).step_by(12)) {
                art.push(write(64, y, line, BROWN));
            }
            controls.push(Control {
                id: SCROLL,
                rect: [264, 284, 280, 336],
                kind: Kind::Scroll {
                    rows: lines.len(),
                    view: VIEW,
                    first,
                },
            });
        }
        (window.art, window.over) = (art, over);
        window.refill(controls);
    }
}
