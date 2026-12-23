//! The status window: the values of the character, and points spent on them.
//!
//! From eco.exe: the window `0x7e8660` and `0x7e8f20`, drawing `0x7e9d40` and `0x7e87e0`, opening and closing `0x7ed570`, points `0x7edf60`,
//! `0x7ecdc0`, `0x7e9a10` and `0x7ec170`, the preview `0x7ebe90`, `0x7ecc80` and `0x7ec7a0`, automatic points `0x7ed190`, tips `0x7ec470`.
//!
//! Not here: green values while a skill changes them.

use crate::info::Texts;
use crate::stock::Deed;
use crate::text::{BROWN, DARK_BROWN, Text};
use crate::ui::{
    Art, CANCEL, CLOSE, Command, Control, Desktop, Font, Kind, LOCK, OK, Painter, Sheet, Sprite,
    Window, blue_digit, brown_digit, caption, digits, message_box, question, red_digit,
    white_digit,
};
use crate::values::Own;
use crate::values::{Values, earned};
use eco_protocol::stats;

pub const STATUS: u16 = 0x82;
/// The questions before and after the points are spent by themselves.
const ASSIGN: u16 = 0x85;
const KEEP: u16 = 0x86;
pub const WINDOWS: [u16; 3] = [STATUS, ASSIGN, KEEP];

const PLUS: u16 = 0x83;
const MINUS: u16 = 0x96;
const AUTO: u16 = 0xA0;
const FOLD: u16 = 0x8A;
/// Opens the list of the dual jobs.
pub const DUAL: u16 = 0x9F;
/// How much lower everything is with a dual job, but for the first lines (`0xcb1dbc`).
const LOWER: i32 = 35;

const HEIGHTS: [i32; 2] = [556, 277];
/// After the last change, before the server is asked what would be.
const PREVIEW_SECONDS: f32 = 0.6;
const GREEN: u32 = 0xFF00_FF00;
/// Never more than this from items (`0xcb1db8`).
const MOST_EXTRA: u64 = 210;

#[derive(Default)]
pub struct Status {
    added: [i32; 6],
    folded: bool,
    since: f32,
    /// What the server was last asked about.
    asked: [i32; 6],
    /// All that can be spent.
    points: i32,
}

/// What a value is written with.
type Digit = fn(i32) -> Sprite;

impl Status {
    pub fn toggle(&mut self, desktop: &mut Desktop, texts: &Texts) {
        if desktop.take(STATUS).is_some() {
            return;
        }
        *self = Self {
            folded: self.folded,
            ..Default::default()
        };
        desktop.open(Window {
            id: STATUS,
            at: (5, 154),
            size: (200, HEIGHTS[usize::from(self.folded)]),
            icon: true,
            badge: Some((0, 0)),
            title: Some(texts.get("GAME_STATUS_TITLE").to_owned()),
            ..Default::default()
        });
    }

    fn totals(&self, values: &Values) -> [i32; 6] {
        std::array::from_fn(|i| values.base[i] + self.added[i])
    }

    /// Something was worn or taken off: what would be is not known any more.
    pub fn changed(&mut self) {
        if self.added != [0; 6] {
            self.asked = [0; 6];
            self.since = PREVIEW_SECONDS;
        }
    }

    pub fn update(
        &mut self,
        dt: f32,
        own: &Own,
        values: &Values,
        desktop: &mut Desktop,
    ) -> Option<Deed> {
        self.points = values.left.unwrap_or(own.levels.points[0]) as i32;
        desktop.window(STATUS)?;
        self.since += dt;
        if self.since <= PREVIEW_SECONDS {
            return None;
        }
        self.since = 0.0;
        let totals = self.totals(values);
        if totals == self.asked {
            return None;
        }
        self.asked = totals;
        Some(Deed::Send(stats::preview(totals)))
    }

    /// One more, or why not.
    fn raise(&mut self, i: usize, values: &Values) -> Result<bool, &'static str> {
        let (left, costs) = values.after(self.points, self.added);
        if costs[i] < 1 || left < costs[i] {
            return Ok(false);
        }
        if values.base[i] + self.added[i] >= values.most(i) {
            return Err("GAME_STATUS_CANT_UP");
        }
        self.added[i] += 1;
        Ok(true)
    }

    /// Spends all points by the tables, which know what is good for a job.
    fn assign(&mut self, own: &Own, values: &Values, plan: &Plan) {
        self.added = [0; 6];
        let class = match own.job {
            0 => 0,
            job => job / 10 + 1,
        };
        let class = if class > 12 { 0 } else { class };
        let Some(order) = plan.orders.get(&class) else {
            return;
        };
        for level in own.levels.level.. {
            let Some(wanted) = plan.wanted.get(&(class, level)) else {
                return;
            };
            for &i in order {
                while values.base[i] + self.added[i] < wanted[i] {
                    match self.raise(i, values) {
                        Ok(true) => {}
                        Ok(false) => return,
                        Err(_) => break,
                    }
                }
            }
        }
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        own: &Own,
        values: &Values,
        desktop: &mut Desktop,
        (plan, texts, text): (&Plan, &Texts, &Text),
    ) -> Option<Deed> {
        match (window, control) {
            (ASSIGN, _) => {
                desktop.close(ASSIGN);
                if control == OK {
                    self.assign(own, values, plan);
                    self.since = 0.0;
                    let size = desktop.size;
                    desktop.open(match self.added == [0; 6] {
                        true => {
                            let text_none = texts.get("GAME_STR_STATUS_ASSIGN_FAIL");
                            message_box(&text_none.replace("$r", "\n"), text, size)
                        }
                        false => question(
                            KEEP,
                            texts.get("GAME_STR_STATUS_ASSIGN_CONFIRM"),
                            text,
                            size,
                        ),
                    });
                }
                None
            }
            (KEEP, _) if control != OK => {
                desktop.close(KEEP);
                None
            }
            (KEEP, _) | (STATUS, OK) => {
                desktop.close(KEEP);
                let added = std::mem::take(&mut self.added);
                Some(Deed::Untried(Some(stats::spend(added))))
            }
            (STATUS, CANCEL) => {
                self.added = [0; 6];
                Some(Deed::Untried(None))
            }
            (STATUS, CLOSE) => {
                desktop.close(STATUS);
                None
            }
            (STATUS, AUTO) => {
                let message = texts.get("GAME_STR_STATUS_ASSIGN").replace("$r", "\n");
                desktop.open(question(ASSIGN, &message, text, desktop.size));
                None
            }
            (STATUS, FOLD) => {
                self.folded = !self.folded;
                let window = desktop.window(STATUS)?;
                window.size.1 = HEIGHTS[usize::from(self.folded)];
                None
            }
            (STATUS, _) => {
                let up = control.checked_sub(PLUS).filter(|&i| i < 6);
                let down = control.checked_sub(MINUS).filter(|&i| i < 6);
                self.since = 0.0;
                if let Some(i) = up {
                    let refused = self.raise(i.into(), values).err()?;
                    return Some(Deed::Line(texts.get(refused).to_owned()));
                }
                let n = &mut self.added[usize::from(down?)];
                *n = (*n - 1).max(0);
                None
            }
            _ => None,
        }
    }

    #[expect(clippy::too_many_arguments)]
    pub fn prepare(
        &self,
        own: &Own,
        values: &Values,
        most: [u32; 2],
        (race, reborn): (u32, bool),
        dual: &str,
        desktop: &mut Desktop,
        texts: &Texts,
        painter: &Painter,
    ) {
        let reset = if desktop.pressed() == Some((STATUS, CANCEL)) {
            146
        } else {
            73
        };
        let Some(window) = desktop.window(STATUS) else {
            return;
        };
        let label = |u, v, w| Sprite(Sheet::Labels, [u, v, w, 12]);
        let load = |u, v, w| Sprite(Sheet::Load, [u, v, w, 12]);
        let small = |at, text: String, color| Art::Text(Font::Small, at, text, color, false);
        let get = |name: &str| texts.get(&format!("GAME_STATUS_{name}")).to_owned();
        // From the left, as many digits as there are.
        let left_digits = |art: &mut Vec<Art>, n: u64, places: usize, at| {
            digits(
                art,
                n,
                n.to_string().len().min(places) as i32,
                at,
                brown_digit,
            );
        };
        let level = if own.cost_limit.is_some() {
            "CL"
        } else {
            "JOBLV"
        };
        let mut art = vec![
            small((9, 22), get("LV"), DARK_BROWN),
            small((110, 22), get(level), DARK_BROWN),
            Art::Sprite(label(48, 24, 48), (9, 42)),
            Art::Sprite(label(144, 24, 48), (9, 57)),
        ];
        let race = match (race, reborn) {
            (0, false) => "HUMAN",
            (1, false) => "ANGEL",
            (2, false) => "DEVIL",
            (0, true) => "HIHUMAN",
            (1, true) => "ARCANGEL",
            (2, true) => "HIDEVIL",
            _ => "DEM",
        };
        let race = texts.get(&format!("GAME_RACE_{race}")).to_owned();
        let job = match own.joint {
            0 => texts.job(own.job as i32),
            joint => texts.get(&format!("GAME_JOINTJOB_{joint}")).to_owned(),
        };
        let job = if job.is_empty() { get("NOVIS") } else { job };
        if own.dual > 0 {
            art.push(Art::Sprite(load(98, 132, 52), (9, 72)));
        }
        for (text, y) in [(race, 42), (job, 57), (dual.to_owned(), 72)] {
            art.push(small((171 - painter.small.width(&text), y), text, BROWN));
        }
        left_digits(&mut art, own.levels.level.into(), 5, (50, 23));
        let job_level = own.job_level();
        left_digits(&mut art, job_level.into(), 5, (150, 23));

        let (left, costs) = values.after(self.points, self.added);
        let mut controls = Vec::new();
        let tip = |rect, name: &str| Control {
            id: 0,
            rect,
            kind: Kind::Tip(get(name).replace("$r", "\n")),
        };
        let words = [(48, 72), (96, 72), (144, 72), (192, 72), (0, 84), (48, 84)];
        for (i, (u, v)) in words.into_iter().enumerate() {
            let y = 80 + 15 * i as i32;
            let total = values.base[i] + self.added[i];
            art.push(Art::Sprite(label(u, v, 48), (9, y)));
            let from = art.len();
            let digit = match self.added[i] > 0 {
                true => blue_digit,
                false if values.higher >> i & 1 != 0 => white_digit as Digit,
                false => brown_digit,
            };
            digits(&mut art, total.max(0) as u64, 5, (45, y), digit);
            if digit(0) == white_digit(0) {
                tint(&mut art[from..], GREEN);
            }
            let sign = if values.added[i] < 0 { 12 } else { 11 };
            art.push(Art::Sprite(brown_digit(sign), (89, y)));
            let added = values.added[i].unsigned_abs().into();
            digits(&mut art, added, 5, (80, y), brown_digit);
            art.push(Art::Light([141, y - 2, 173, y + 14]));
            digits(&mut art, costs[i].max(0) as u64, 4, (141, y), brown_digit);
            let id = i as u16;
            // What is grey is in another corner of the picture.
            let round = |id, x, v, grey, can| {
                let (at, looks) = match can {
                    true => ((186, v), [0, 1, 3, 2, 0]),
                    false => ((grey, 191), [0; 5]),
                };
                let button = Control::button(id, [x, y - 1, 14, 14], Sheet::Part40, at);
                button.looks(looks).when(can)
            };
            let can = total < values.most(i) && costs[i] <= left;
            controls.extend([
                round(PLUS + id, 177, 93, 146, can),
                round(MINUS + id, 124, 149, 160, self.added[i] > 0),
            ]);
            for (x0, x1, name) in [
                (60, 80, "DEFAULT"),
                (100, 120, "RISE"),
                (141, 173, "NEEDBONUS"),
            ] {
                controls.push(tip([x0, y - 4, x1, y + 12], name));
            }
            let name = ["STR", "DEX", "INT", "VIT", "AGI", "MAG"][i];
            controls.push(tip([9, y, 57, y + 12], name));
        }
        art.push(Art::Sprite(load(0, 120, 88), (9, 198)));
        art.push(Art::Sprite(load(0, 132, 88), (9, 215)));
        art.push(Art::Sprite(load(98, 120, 113), (9, 232)));
        left_digits(&mut art, earned(own.levels.level).into(), 5, (123, 199));
        left_digits(&mut art, values.extra.into(), 3, (123, 215));
        art.push(Art::Sprite(brown_digit(10), (154, 215)));
        left_digits(&mut art, MOST_EXTRA, 3, (158, 215));
        left_digits(&mut art, left.max(0) as u64, 5, (123, 232));
        for (rect, name) in [
            ([9, 42, 57, 54], "RACE"),
            ([9, 57, 57, 69], "JOB"),
            ([9, 195, 97, 207], "LVBONUS"),
            ([9, 215, 97, 227], "EX_POINT"),
            ([9, 232, 122, 244], "BONUS"),
            ([54, 174, 147, 195], "AUTO"),
            ([20, 249, 93, 270], "OK"),
            ([107, 249, 180, 270], "CANCEL"),
            (
                [181, 231, 195, 245],
                if self.folded { "EXP_PLUS" } else { "EXP_MINUS" },
            ),
        ] {
            controls.push(tip(rect, name));
        }
        let wide = |id, x, y, w, u, v| Control::button(id, [x, y, w, 21], Sheet::Part40, (u, v));
        let fold = if self.folded { 93 } else { 149 };
        controls.extend([
            wide(AUTO, 54, 174, 93, 93, 107).looks([0, 1, 3, 2, 0]),
            wide(OK, 20, 249, 73, 0, 191).looks([0, 1, 1, 2, 0]),
            // The pressed one is in the next column.
            wide(CANCEL, 107, 249, 73, reset, 212).looks([0, 1, 1, 0, 0]),
            Control::button(FOLD, [181, 231, 14, 14], Sheet::Part40, (186, fold))
                .looks([0, 1, 3, 2, 0]),
            caption(CLOSE, 200, 0, false),
            caption(LOCK, 200, 1, false),
        ]);
        if !self.folded {
            self.lower(&mut art, &mut controls, own, values, most, texts);
        }
        let mut height = HEIGHTS[usize::from(self.folded)];
        if own.dual > 0 {
            lower(&mut art, &mut controls, LOWER);
            height += LOWER;
            controls.push(tip([54, 87, 147, 108], "DUAL_B"));
            controls.push(wide(DUAL, 54, 87, 93, 0, 107).looks([0, 1, 3, 2, 0]));
        }
        if own.cost_limit.is_some() {
            take_points_out(&mut art, &mut controls);
        }
        window.size.1 = height;
        window.art = art;
        window.refill(controls);
    }

    /// The part that can be folded away.
    fn lower(
        &self,
        art: &mut Vec<Art>,
        controls: &mut Vec<Control>,
        own: &Own,
        values: &Values,
        most: [u32; 2],
        texts: &Texts,
    ) {
        for y in [274, 318, 361, 406, 496, 534] {
            let line = Sprite(Sheet::Frames, [16, 84, 16, 16]);
            art.push(Art::Stretch(line, [1, y, 199, y + 16]));
        }
        let get = |name: &str| {
            texts
                .get(&format!("GAME_STATUS_{name}"))
                .replace("$r", "\n")
        };
        for (at, name) in [
            ((120, 320), "MIN"),
            ((166, 320), "MAX"),
            ((120, 364), "PERCENT"),
            ((166, 364), "MINUS"),
        ] {
            art.push(Art::Text(Font::Small, at, get(name), DARK_BROWN, false));
        }
        let preview = values.preview.as_ref().filter(|_| self.added != [0; 6]);
        let fighting = |i: usize| {
            let then = preview.map(|p| i64::from(p.0[i]));
            (i64::from(values.fighting[i]), then)
        };
        let life = |i: usize| (own.most[i] as i64, preview.map(|p| i64::from(p.1[i])));
        let load = |i: usize| {
            (
                i64::from(most[i] / 10),
                preview.map(|p| i64::from(p.2[i] / 10)),
            )
        };
        let kind = usize::from(values.attack).min(2);
        let label = |u, v| Sprite(Sheet::Labels, [u, v, 48, 12]);
        let word = |u, v, w| Sprite(Sheet::Load, [u, v, w, 12]);
        let wrp = Sprite(Sheet::Labels2, [24, 240, 19, 12]);
        // Row, picture, left and right value, name of the tips, and where they end.
        let rows = [
            (277, label(144, 108), life(0), None, "HP", 55),
            (291, label(192, 108), life(1), None, "MP", 55),
            (305, label(0, 120), life(2), None, "SP", 55),
            (
                333,
                word(0, 72, 64),
                fighting(1 + kind),
                Some(fighting(4 + kind)),
                "ATK",
                73,
            ),
            (
                347,
                word(73, 72, 64),
                fighting(7),
                Some(fighting(8)),
                "MATK",
                73,
            ),
            (
                378,
                word(0, 84, 64),
                fighting(9),
                Some(fighting(10)),
                "DEF",
                73,
            ),
            (
                392,
                word(73, 84, 64),
                fighting(11),
                Some(fighting(12)),
                "MDEF",
                73,
            ),
            (411, word(146, 72, 77), fighting(13), None, "SHIT", 86),
            (425, word(146, 84, 77), fighting(14), None, "LHIT", 86),
            (439, word(0, 96, 77), fighting(15), None, "SAVOID", 86),
            (453, word(0, 108, 77), fighting(16), None, "LAVOID", 86),
            (467, word(85, 96, 52), fighting(17), None, "ASPD", 61),
            (481, word(85, 108, 52), fighting(18), None, "CSPD", 61),
            (503, word(146, 96, 52), load(1), None, "PAYL", 61),
            (517, word(146, 108, 52), load(0), None, "CAPA", 61),
            (537, wrp, (values.wrp.into(), None), None, "WRP", 54),
        ];
        let mut tip = |rect, name: &str| {
            controls.push(Control {
                id: 0,
                rect,
                kind: Kind::Tip(get(name)),
            });
        };
        for (y, picture, value, other, name, end) in rows {
            art.push(Art::Sprite(picture, (9, y)));
            let (x, places) = if name == "WRP" { (84, 9) } else { (108, 5) };
            compared(art, value, places, (x, y));
            tip([9, y, end, y + 12], name);
            if let Some(other) = other {
                art.push(Art::Sprite(
                    Sprite(Sheet::Labels, [0, 72, 48, 12]),
                    (149, y),
                ));
                compared(art, other, 5, (154, y));
                tip([155, y, 195, y + 12], &format!("{name}_R"));
            }
            // Those with one value of a fight have no tip there.
            if !(400..500).contains(&y) {
                let (from, to) = match name {
                    "HP" | "MP" | "SP" => (109, 155),
                    "PAYL" | "CAPA" | "WRP" => (105, 150),
                    _ => (105, 145),
                };
                tip([from, y, to, y + 12], &format!("{name}_L"));
            }
        }
        tip([120, 364, 144, 376], "BALOON_PERCENT");
        tip([166, 364, 190, 376], "BALOON_MINUS");
    }
}

/// Now and then: blue if it gets better, red if it gets worse.
fn compared(art: &mut Vec<Art>, (now, then): (i64, Option<i64>), places: i32, at: (i32, i32)) {
    let digit = match then {
        Some(then) if then > now => blue_digit,
        Some(then) if then < now => red_digit as Digit,
        _ => brown_digit,
    };
    let value = then.unwrap_or(now).max(0) as u64;
    digits(art, value, places, at, digit);
}

/// A DEM has no job and no points to give out (`UI_STATUS BASEDEM` of the table of windows).
fn take_points_out(art: &mut Vec<Art>, controls: &mut Vec<Control>) {
    let gone = |x: i32, y: i32| match y {
        57..=70 | 170..=230 | 232..=271 => true,
        75..170 => x >= 120,
        _ => false,
    };
    art.retain(|piece| match piece {
        Art::Sprite(_, at) | Art::Tint(_, at, _) | Art::Text(_, at, ..) => !gone(at.0, at.1),
        Art::Light([x, y, ..]) => !gone(*x, *y),
        _ => true,
    });
    controls.retain(|c| !gone(c.rect[0], c.rect[1]));
}

/// Moves everything below the first lines down.
fn lower(art: &mut [Art], controls: &mut [Control], by: i32) {
    for piece in art {
        let tops: [&mut i32; 2] = match piece {
            Art::Sprite(_, at) | Art::Tint(_, at, _) | Art::Text(_, at, ..) => [&mut at.1, &mut 0],
            Art::Light([_, top, _, bottom]) | Art::Stretch(_, [_, top, _, bottom]) => [top, bottom],
            _ => continue,
        };
        if *tops[0] > 75 {
            tops.into_iter().for_each(|y| *y += by);
        }
    }
    for control in controls.iter_mut().filter(|c| c.rect[1] > 75) {
        control.rect[1] += by;
        control.rect[3] += by;
    }
}

fn tint(art: &mut [Art], color: u32) {
    for piece in art {
        if let Art::Sprite(sprite, at) = *piece {
            *piece = Art::Tint(sprite, at, color);
        }
    }
}

/// `status_assign.csv` and `status_assign_pri.csv`: which values a job wants at a level, and in which order.
#[derive(Default)]
pub struct Plan {
    pub wanted: std::collections::HashMap<(u32, u32), [i32; 6]>,
    pub orders: std::collections::HashMap<u32, Vec<usize>>,
}

impl Plan {
    pub fn new(wanted: &[Vec<String>], orders: &[Vec<String>]) -> Self {
        let number = |r: &[String], i: usize| r.get(i).and_then(|c| c.parse::<u32>().ok());
        let six = |r: &[String], from| {
            std::array::from_fn::<i32, 6, _>(|i| number(r, from + i).unwrap_or(0) as i32)
        };
        let wanted = wanted.iter().filter_map(|r| {
            let key = (number(r, 0)?, number(r, 1)?);
            Some((key, six(r, 2)))
        });
        let orders = orders.iter().filter_map(|r| {
            let ranks = six(r, 1);
            let mut order: Vec<_> = (0..6).filter(|&i| ranks[i] > 0).collect();
            order.sort_by_key(|&i| ranks[i]);
            Some((number(r, 0)?, order))
        });
        Self {
            wanted: wanted.collect(),
            orders: orders.collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Tables;
    use std::path::Path;

    #[test]
    fn points_are_spent_by_the_tables() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        // STR DEX VIT AGI INT, and MAG DEX VIT INT for those who cast.
        assert_eq!(tables.plan.orders[&1], [0, 1, 3, 4, 2]);
        assert_eq!(tables.plan.orders[&5], [5, 1, 3, 2]);
        let values = Values {
            base: [8, 3, 3, 10, 4, 3],
            cost: [2, 1, 1, 2, 1, 1],
            ..Default::default()
        };
        let mut own = Own::default();
        own.levels.level = 1;
        let mut status = Status {
            points: 2,
            ..Default::default()
        };
        // A novice of the first level gets STR 9 for its two points.
        status.assign(&own, &values, &tables.plan);
        assert_eq!(status.added, [1, 0, 0, 0, 0, 0]);
        assert_eq!(status.raise(0, &values), Ok(false));
        // At the top the client says so.
        status.points = 1000;
        status.added = [92, 0, 0, 0, 0, 0];
        assert!(status.raise(0, &values).is_err());
        assert!(status.raise(1, &values).is_ok_and(|up| up));
    }
}
