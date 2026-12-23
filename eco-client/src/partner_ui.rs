//! The window with all about the own partner: values, growth, what it wears and what it eats.
//!
//! From eco.exe: `CPartnerDetailWnd` `0x5b92f0`, its parts `0x5b95b0` and `0x5beca0`, what it draws `0x5bbfa0`, values `0x5bddb0`,
//! name and kind `0x5bd230`, snacks `0x5bd880`, growth `0x5bbbf0` and `0x5bc900`, items `0x5bcf60`, `0x5bd0d0` and `0x5bcf00`.

use crate::hud::bar_digit;
use crate::info::Texts;
use crate::partners::{COSTUME, FOOD, Own, PLACE, RIDE_PARTNER, WEAPON, rank};
use crate::stock::{self, Deed, ITEMS, Shelf};
use crate::text::BROWN;
use crate::ui::{
    Art, At, CANCEL, CLOSE, Control, Desktop, Drop, Font, Kind, OK, Painter, Sheet, Slot, Sprite,
    Window, caption, digits, text,
};
use eco_protocol::partner::{self, Values};
use eco_render::ui::Rect;

pub const DETAIL: u16 = 0x2968;
const FOLD: u16 = 9;
const PLUS: u16 = 0x2982;
const MINUS: u16 = 0x2988;
/// Weapon and armour.
const GEAR: u16 = 0x2990;
/// Whether it is fed without being asked, which the field changes.
pub const AUTOMATIC: u16 = 0x2992;
const SNACK: u16 = 0x2993;
const SCROLL: u16 = 0x2998;

/// Whole, and folded.
const HEIGHTS: [i32; 2] = [566, 66];
const WIDTH: i32 = 566;
const VIEW: usize = 4;
const MOST_SNACKS: usize = 20;
const MOST_GROWTH: u8 = 100;
/// Values are asked for at most this often.
const ASK_SECONDS: f32 = 0.6;
/// A button that is held down starts to repeat after this, and then goes this fast.
const HOLD_SECONDS: f32 = 0.5;
const REPEAT_SECONDS: f32 = 0.025;

const WHITE: u32 = u32::MAX;
const GREY: u32 = 0xFF5F_5F5F;
const BLUE: u32 = 0xFF00_99FF;
const RED: u32 = 0xFFFF_0033;

#[derive(Default)]
pub struct Detail {
    folded: bool,
    /// Points that are spent but not sent.
    added: [u8; 6],
    preview: Option<Values>,
    /// Since values were asked for, and whether that has to be done again.
    since: f32,
    changed: bool,
    held: f32,
}

/// In the order of the window: those of [`Values`], the attack being that of its own kind.
fn shown(values: &Values, attack: u8) -> [u32; 17] {
    let attack = usize::from(attack.max(1));
    let rest = |i: usize| values.rest.get(i).copied().unwrap_or(0);
    let [hp, mp, sp] = values.most;
    let [a, b] = [rest(attack), rest(attack + 3)];
    let others = [7, 8, 13, 14, 10, 9, 12, 11, 15, 16, 17, 18].map(rest);
    let mut all = [hp, mp, sp, a, b, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    all[5..].copy_from_slice(&others);
    all
}

/// Hours and minutes to the next meal, a minute that has begun counts.
fn clock(seconds: f32) -> String {
    let minutes = (seconds as u32).div_ceil(60);
    match seconds {
        ..=0.0 => "-- : --".to_owned(),
        _ => format!("{:02} : {:02}", minutes / 60, minutes % 60),
    }
}

impl Detail {
    pub fn toggle(&mut self, desktop: &mut Desktop, texts: &Texts) {
        if desktop.take(DETAIL).is_some() {
            return;
        }
        *self = Self::default();
        let size = (WIDTH, HEIGHTS[0]);
        desktop.open(Window {
            id: DETAIL,
            at: ((desktop.size.0 - size.0) / 2, (desktop.size.1 - size.1) / 2),
            size,
            title: Some(texts.get("GAME_PARTNERDETAILWND_TITTLE").to_owned()),
            ..Default::default()
        });
    }

    fn spent(&self) -> u16 {
        self.added.iter().map(|n| u16::from(*n)).sum()
    }

    /// The server has told other values.
    pub fn news(&mut self) {
        self.changed |= self.spent() > 0;
    }

    pub fn previewed(&mut self, values: Values) {
        self.preview = Some(values);
    }

    /// The points are spent. Gives what was added to each value.
    pub fn raised(&mut self) -> [u8; 6] {
        (self.preview, self.changed) = (None, false);
        std::mem::take(&mut self.added)
    }

    fn step(&mut self, control: u16, own: &Own) {
        let i = usize::from(control.saturating_sub(PLUS));
        if let Some(added) = self.added.get(i) {
            let room = own.basic.growth[i].saturating_add(*added) < MOST_GROWTH;
            if self.spent() < own.basic.points && room {
                (self.added[i], self.changed) = (added + 1, true);
            }
        } else if let Some(added) = self.added.get_mut(i - 6).filter(|n| **n > 0) {
            (*added, self.changed) = (*added - 1, true);
        }
    }

    pub fn update(&mut self, dt: f32, own: &Own, desktop: &mut Desktop) -> Option<Deed> {
        desktop.window(DETAIL)?;
        self.since += dt;
        match desktop.pressed() {
            Some((DETAIL, button @ PLUS..GEAR)) if button < PLUS + 12 => {
                self.held += dt;
                if self.held > HOLD_SECONDS + REPEAT_SECONDS {
                    self.held -= REPEAT_SECONDS;
                    self.step(button, own);
                }
            }
            _ => self.held = 0.0,
        }
        if !self.changed || self.since <= ASK_SECONDS {
            return None;
        }
        (self.changed, self.since) = (false, 0.0);
        let growth = std::array::from_fn(|i| own.basic.growth[i].saturating_add(self.added[i]));
        Some(Deed::Send(partner::preview(own.basic.slot, growth)))
    }

    pub fn command(&mut self, control: u16, own: &Own, desktop: &mut Desktop) -> Vec<Deed> {
        match control {
            CLOSE => desktop.close(DETAIL),
            FOLD => {
                self.folded = !self.folded;
                if let Some(window) = desktop.window(DETAIL) {
                    window.size.1 = HEIGHTS[usize::from(self.folded)];
                }
            }
            OK if self.spent() > 0 => {
                let basic = &own.basic;
                let packet = partner::raise(basic.slot, basic.reborn, self.added);
                return vec![Deed::Send(packet)];
            }
            CANCEL => (self.added, self.preview, self.changed) = ([0; 6], None, false),
            PLUS..GEAR => self.step(control, own),
            _ => {}
        }
        Vec::new()
    }

    /// What the mouse did with an item in the window, or let go of there.
    pub fn mouse(&mut self, own: &Own, desktop: &mut Desktop, shelf: &Shelf) -> Vec<Deed> {
        let Some(worn) = shelf.bag.worn(PLACE) else {
            return Vec::new();
        };
        let class = |kind: u32| shelf.tables.items.get(&kind).map_or(0, |r| r.class);
        let book = &shelf.tables.pets;
        let row = shelf.tables.items.get(&worn.kind);
        let info = row.and_then(|r| book.partner(r.pet));
        let (bare, ridden) = (
            info.is_none_or(|i| i.bare),
            class(worn.kind) == RIDE_PARTNER,
        );
        let slot = own.basic.slot;
        let twice = desktop.twice.take_if(|(window, _)| *window == DETAIL);
        let drop = desktop.dropped.take_if(|d| {
            d.from == DETAIL || d.from == ITEMS && d.to.is_some_and(|(window, _)| window == DETAIL)
        });
        let taken = match (twice, drop) {
            (Some((_, kind)), _) => Some(kind),
            (_, Some(d)) if d.from == DETAIL => {
                // Out of all windows only snacks can be let go of (`0x5bc890`).
                let away = match d.to {
                    Some((window, _)) => window != DETAIL,
                    None => !matches!(class(d.item), WEAPON | COSTUME),
                };
                away.then_some(d.item)
            }
            _ => None,
        };
        if let Some(kind) = taken {
            let packet = match class(kind) {
                WEAPON => partner::wear(slot, None, partner::WEAPON),
                COSTUME => partner::wear(slot, None, partner::ARMOUR),
                _ => partner::snack(false, kind),
            };
            return vec![Deed::Send(packet)];
        }
        let Some(Drop { item, to, .. }) = drop else {
            return Vec::new();
        };
        let Some(item) = shelf.bag.get(item) else {
            return Vec::new();
        };
        let line = |name: &str| vec![Deed::Line(shelf.texts.get(name).to_owned())];
        let control = to.and_then(|(_, control)| control).unwrap_or(0);
        let class = class(item.kind);
        let wears = info.is_some_and(|i| book.can_wear(i, own.basic.rank, item.kind, class));
        let (on_gear, on_snack) = (
            (GEAR..GEAR + 2).contains(&control),
            (SNACK..SCROLL).contains(&control),
        );
        match () {
            () if on_gear && !wears => line("GAME_HAVE_NOT_EQUIP_COND"),
            () if on_snack && class != FOOD => line("GAME_HAVE_NOT_SETTING_COND"),
            () if !wears && class != FOOD => line("GAME_HAVE_NOT_COND"),
            () if bare || own.snacks.contains(&item.kind) => Vec::new(),
            () if class == FOOD => vec![Deed::Send(partner::snack(true, item.kind))],
            () if ridden || item.count < 1 => Vec::new(),
            () => {
                let place = u8::from(class == COSTUME);
                vec![Deed::Send(partner::wear(slot, Some(item.id), place))]
            }
        }
    }

    /// `level` of the player, and whether its map makes nothing of the difference.
    pub fn prepare(
        &self,
        own: &Own,
        (level, even): (u32, bool),
        desktop: &mut Desktop,
        shelf: &mut Shelf,
        painter: &Painter,
    ) {
        let Some((window, worn)) = desktop.window(DETAIL).zip(shelf.bag.worn(PLACE)) else {
            return;
        };
        let (tables, texts, basic) = (shelf.tables, shelf.texts, &own.basic);
        let get = |name: String| {
            texts
                .get(&format!("GAME_PARTNERDETAILWND_{name}"))
                .replace("$r", "\n")
        };
        let row = tables.items.get(&worn.kind);
        let info = row.and_then(|r| tables.pets.partner(r.pet));
        let ridden = row.is_some_and(|r| r.class == RIDE_PARTNER);
        let bare = ridden || info.is_some_and(|i| i.bare);
        let write = |at, font, line: String, color| text(painter, at, font, line, color, At::Left);
        let small = |at, line: String, color| write(at, Font::Small, line, color);
        let frames = |rect: [i32; 4]| Sprite(Sheet::Frames, rect);
        let upright = frames([32, 84, 16, 16]);
        let across = frames([16, 84, 16, 16]);
        let name = stock::name(worn, tables, texts);

        let mut art = vec![
            Art::Stretch(upright, [443, 16, 459, 65]),
            write([3, 27, 300, 16], Font::Usual, name.clone(), BROWN),
            small([349, 19, 60, 12], get("LEVEL".into()), BROWN),
            small([395, 19, 60, 12], basic.level.to_string(), BROWN),
            small([445, 31, 102, 12], get("TRUST".into()), BROWN),
        ];
        for (u, x, right) in [(198, 352, 358), (204, 358, 426), (210, 426, 432)] {
            art.push(Art::Stretch(frames([u, 57, 6, 15]), [x, 38, right, 53]));
        }
        let full = (basic.experience.min(1000) as f32 * 0.001 * 76.0) as i32;
        if full > 0 {
            let fill = frames([207, 36, 6, 11]);
            art.push(Art::Stretch(fill, [354, 40, 354 + full, 51]));
        }
        let sign = |u, v, w, h| Sprite(Sheet::Digits, [u, v, w, h]);
        digits(
            &mut art,
            (basic.experience / 10).into(),
            2,
            (390, 40),
            bar_digit,
        );
        art.push(Art::Sprite(sign(189, 39, 3, 6), (410, 45)));
        digits(
            &mut art,
            (basic.experience % 10).into(),
            1,
            (410, 40),
            bar_digit,
        );
        art.push(Art::Sprite(sign(191, 33, 9, 11), (422, 40)));
        let trust = i32::from(basic.trust.min(9));
        let heart = [127 + 16 * (trust / 5), 43 + 16 * (trust % 5), 16, 16];
        art.push(Art::Sprite(Sprite(Sheet::Part30, heart), (535, 32)));

        let tip = |[x, y, w, h]: [i32; 4], tip: String| Control {
            id: 0,
            rect: [x, y, x + w, y + h],
            kind: Kind::Tip(tip),
        };
        let slot = |id, [x, y]: [i32; 2], slot| Control {
            id,
            rect: [x, y, x + 34, y + 34],
            kind: Kind::Slot(slot),
        };
        // Usual, and where nothing can be changed.
        let usual = |on: bool| Some(frames([if on { 104 } else { 140 }, 0, 36, 36]));
        let mut picture = shelf.slot(worn, true);
        (picture.item, picture.frame) = (None, usual(false));
        let mut controls = vec![
            tip([3, 27, 300, 16], name),
            tip([535, 32, 16, 16], get(format!("BALLOON_COLOR{trust}"))),
            slot(0, [308, 24], picture),
            caption(FOLD, WIDTH, 1, false),
            stock::cross(WIDTH),
        ];
        if self.folded {
            art.push(Art::Stretch(across, [1, 65, WIDTH - 1, 81]));
            (window.art, window.over) = (art, Vec::new());
            window.refill(controls);
            return;
        }
        art.extend([
            Art::Stretch(upright, [273, 65, 289, HEIGHTS[0]]),
            Art::Stretch(across, [1, 65, WIDTH - 1, 81]),
            Art::Stretch(across, [1, 349, WIDTH - 1, 365]),
        ]);
        for (at, name) in [
            ([3, 68, 120, 12], "PARAM_TAG"),
            ([276, 68, 120, 12], "STATUS_TAG"),
            ([3, 352, 120, 12], "EQUIP_TAG0"),
            ([3, 432, 120, 12], "EQUIP_TAG1"),
            ([276, 352, 120, 12], "FOOD_TAG"),
        ] {
            art.push(write(at, Font::Usual, get(name.into()), BROWN));
        }

        let attack = info.map_or(0, |i| i.attack);
        let values = shown(&own.values, attack);
        let then = self.preview.as_ref().filter(|_| self.spent() > 0);
        let then = then.map(|v| shown(v, attack));
        for (i, value) in values.into_iter().enumerate() {
            let (x, right, y) = match i as i32 {
                n @ 0..9 => (8, 105, 90 + 14 * n),
                n => (8 + 134, 105 + 130, 90 + 14 * (n - 9)),
            };
            let new = then.map_or(value, |then| then[i]);
            let color = if new > value { BLUE } else { BROWN };
            let gone = ridden && matches!(i, 1 | 2);
            let (number, colors) = match gone {
                true => ("-".to_owned(), [GREY; 2]),
                false => (new.to_string(), [BROWN, color]),
            };
            art.push(small([x, y, 60, 12], get(format!("PARAM{i}")), colors[0]));
            art.push(small([right, y, 25, 12], number, colors[1]));
            controls.push(tip([x, y, 60, 12], get(format!("PARAM_BALLOON{i}"))));
        }
        let (system, kinds) = tables.pets.system(info.map_or(0, |i| i.system));
        let kind = |i| texts.get(&format!("GAME_ITEM_PARTNER_KIND_STR_{i}"));
        let kinds: String = (0..10).filter(|i| kinds >> i & 1 != 0).map(kind).collect();
        let attack_kind = texts.get("GAME_ITEM_PARTNER_ATKTYPE").to_owned();
        let attack = texts.get(&format!("GAME_ITEM_PARTNER_ATKTYPE{attack}"));
        let reborn = get(format!("PARAM_TRANS{}", u8::from(basic.reborn)));
        let (kinds, grey) = match ridden {
            true => ("-".to_owned(), GREY),
            false => (kinds, BROWN),
        };
        for (y, name, value, color) in [
            (230, get("PARAM_TYPE".into()), system.to_owned(), BROWN),
            (244, get("PARAM_KIND".into()), kinds, grey),
            (258, attack_kind, attack.to_owned(), BROWN),
            (272, get("PARAM_TRANS_TAG".into()), reborn, BROWN),
        ] {
            art.push(small([8, y, 22, 12], name, color));
            art.push(small([83, y, 77, 12], value, color));
        }
        if u32::from(basic.level) > level + 30 && !even {
            let line = get("PARAM_PENALTY".into());
            art.push(write([8, 292, 280, 14], Font::Usual, line, RED));
        }

        let (letter, parts) = rank(basic.rank);
        let letter = [34 * (letter as i32 % 7), 34 * (letter as i32 / 7), 34, 34];
        art.push(Art::Sprite(Sprite(Sheet::Part40, letter), (294, 90)));
        let bar = Sprite(Sheet::Part40, [0, 68, 203, 25]);
        art.push(Art::Sprite(bar, (333, 95)));
        for i in 0..parts as i32 {
            let w = if i == 8 { 19 } else { 18 };
            let part = Sprite(Sheet::Part40, [18 * i, 93, w, 14]);
            art.push(Art::Sprite(part, (359 + 19 * i, 101)));
        }
        let rate = match basic.rate {
            0 => 1.0,
            rate => f32::from(rate) * 0.01,
        };
        art.extend([
            Art::Light([338, 126, 478, 146]),
            Art::Light([338, 151, 460, 171]),
            small([338, 126, 72, 12], get("STATUS_TIMETAG".into()), BROWN),
            small([422, 126, 48, 12], clock(own.meal), BROWN),
            small([338, 151, 60, 12], get("STATUS_TRUSTTAG".into()), BROWN),
            small([404, 151, 48, 12], format!("\u{d7}{rate:.2}"), BROWN),
        ]);

        let middle =
            |at, line: String, color| text(painter, at, Font::Small, line, color, At::Middle);
        let left = basic.points.saturating_sub(self.spent());
        art.push(small(
            [364, 178, 54, 12],
            get("STATUS_GROWTH".into()),
            BROWN,
        ));
        art.push(middle([440, 182, 60, 12], left.to_string(), BROWN));
        controls.push(tip(
            [364, 178, 136, 16],
            texts.get("GAME_STATUS_BONUS").to_owned(),
        ));
        for i in 0..6 {
            let (y, n) = (203 + 20 * i as i32, i as u16);
            let added = self.added[i];
            let total = basic.growth[i].saturating_add(added);
            for (x, right) in [(311, 495), (495, 523)] {
                let edge: Rect = [x, y - 2, right, y + 14];
                art.push(Art::Fill(edge, 0xFFF3_8000));
                let inner = [x + 1, y - 1, right - 1, y + 13];
                art.push(Art::Fill(inner, 0xFFCC_3300));
            }
            let color = if added > 0 { BLUE } else { WHITE };
            let guiding = [313, y, 180, 12];
            art.push(middle(guiding, get(format!("STATUS_GUIDING{i}")), WHITE));
            art.push(middle([497, y, 24, 12], total.to_string(), color));
            controls.push(tip(guiding, get(format!("STATUS_GUIDING_BALLOON{i}"))));
            let arrow = |id, y, u, can| {
                Control::button(id, [523, y, 14, 8], Sheet::Buttons, (u, 206)).when(can)
            };
            controls.extend([
                arrow(PLUS + n, y - 2, 224, left > 0 && total < MOST_GROWTH),
                arrow(MINUS + n, y + 6, 238, added > 0),
            ]);
        }
        let button = |id, x, u| Control::button(id, [x, 325, 56, 16], Sheet::Buttons, (u, 0));
        controls.extend([button(OK, 339, 0), button(CANCEL, 438, 56)]);

        for (i, (y, kind)) in [378, 458].into_iter().zip(basic.gear).enumerate() {
            let mut place = Slot::default();
            if let Some(row) = tables.items.get(&kind).filter(|_| kind > 0) {
                place = shelf.slot(&stock::as_new(kind, tables), true);
                place.item = Some(kind);
                let color = if bare { GREY } else { BROWN };
                art.push(small([48, y + 7, 216, 12], row.name.clone(), color));
            }
            place.frame = usual(!bare);
            controls.push(slot(GEAR + i as u16, [14, y], place));
        }
        let bare = info.is_some_and(|i| i.bare);
        let (automatic, color) = match bare {
            true => ("FOOD_CHK_NO", RED),
            false => ("FOOD_CHK", BROWN),
        };
        art.push(small([375, 355, 60, 12], get(automatic.into()), color));
        if !bare {
            controls.push(Control {
                id: AUTOMATIC,
                rect: [360, 359, 372, 371],
                kind: Kind::Check(own.automatic),
            });
        }
        let mut over = Vec::new();
        let rows = own.snacks.len();
        let first = window.scrolled(SCROLL).min(rows.saturating_sub(VIEW));
        for i in 0..VIEW {
            let y = 380 + 40 * i as i32;
            let kind = own.snacks.get(first + i).copied();
            let mut place = Slot::default();
            let mut on = !bare;
            if let Some(kind) = kind {
                let have = shelf.bag.items.iter().filter(|item| item.kind == kind);
                let have: u32 = have.map(|item| u32::from(item.count)).sum();
                on &= have > 0;
                place = shelf.slot(&stock::as_new(kind, tables), true);
                place.item = Some(kind);
                let name = tables.items.get(&kind).map_or("", |r| &r.name);
                let colors = if on { [BROWN, WHITE] } else { [GREY; 2] };
                art.push(small([320, y + 5, 216, 12], name.to_owned(), colors[0]));
                let count = have.min(999).to_string();
                let mut count = text(
                    painter,
                    [300, y + 18, 18, 12],
                    Font::Small,
                    count,
                    colors[1],
                    At::Right,
                );
                if let Art::Text(.., shadow) = &mut count {
                    *shadow = true;
                }
                // It stands on the picture of the snack.
                over.push(count);
            }
            place.frame = usual(on);
            controls.push(slot(SNACK + i as u16, [285, y], place));
        }
        let count = format!("{rows:2}");
        art.push(text(
            painter,
            [516, 540, 12, 12],
            Font::Small,
            count,
            BROWN,
            At::Right,
        ));
        art.push(small([528, 540, 24, 12], format!("/ {MOST_SNACKS}"), BROWN));
        controls.push(Control {
            id: SCROLL,
            rect: [544, 380, 560, 534],
            kind: Kind::Scroll {
                rows,
                view: VIEW,
                first,
            },
        });
        (window.art, window.over) = (art, over);
        window.refill(controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_protocol::partner::Basic;

    #[test]
    fn growth_is_spent_and_asked_for() {
        let (mut detail, mut desktop) = (Detail::default(), Desktop::default());
        desktop.resize((1024, 768));
        let own = Own {
            basic: Basic {
                slot: 5,
                points: 2,
                growth: [99, 0, 0, 0, 0, 0],
                ..Default::default()
            },
            ..Default::default()
        };
        desktop.open(Window {
            id: DETAIL,
            ..Default::default()
        });
        detail.step(MINUS, &own);
        assert_eq!(detail.spent(), 0);
        // Neither above 100 nor more points than there are.
        for plus in [0, 0, 1, 1] {
            detail.step(PLUS + plus, &own);
        }
        assert_eq!(detail.added, [1, 1, 0, 0, 0, 0]);
        assert!(detail.update(0.5, &own, &mut desktop).is_none());
        let asked = detail.update(0.2, &own, &mut desktop);
        let packet = partner::preview(5, [100, 1, 0, 0, 0, 0]);
        assert!(matches!(asked, Some(Deed::Send(p)) if p == packet));
        assert!(detail.update(0.7, &own, &mut desktop).is_none());
        // The last one taken back asks again.
        detail.step(MINUS, &own);
        detail.step(MINUS + 1, &own);
        assert!(detail.update(0.1, &own, &mut desktop).is_some());
        detail.step(PLUS + 1, &own);
        assert_eq!((detail.raised()[1], detail.spent()), (1, 0));
    }

    #[test]
    fn values_and_time() {
        let values = Values {
            most: [100, 200, 300],
            rest: (0..19).collect(),
        };
        let all = shown(&values, 2);
        assert_eq!(all[..11], [100, 200, 300, 2, 5, 7, 8, 13, 14, 10, 9]);
        assert_eq!(shown(&Values::default(), 0), [0; 17]);
        assert_eq!(clock(0.0), "-- : --");
        assert_eq!(clock(3541.0), "01 : 00");
        assert_eq!(clock(61.0), "00 : 02");
    }
}
