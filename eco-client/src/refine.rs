//! The windows to add a slot for cards to an item, and to make a better card out of several.
//!
//! From eco.exe, slots and cards: opening `0x728920` `0x7251b0`, places `0x726450` `0x7231f0`, the first list `0x727bc0`
//! `0x7246a0`, choosing `0x7280e0` `0x724a70`, taking back `0x727a50` `0x724540`, texts `0x725be0` `0x722920`, what goes together
//! `0x726210` `0x722de0`, drawing `0x727110` `0x723d10`, starting `0x728b80` `0x7254a0`, the answer `0x7277a0` `0x7242b0`, how it
//! went `0x7262c0` `0x722e90`.

use crate::item_more;
use crate::look::{LEVEL, Tables};
use crate::making::{Help, Part, title};
use crate::rows::{Line, List, icon};
use crate::stock::{Deed, Shelf, as_new, cross, name};
use crate::text::{BROWN, Text};
use crate::ui::{
    Art, At, CANCEL, Command, Control, Desktop, Font, Kind, OK, Painter, Sheet, Slot, Sprite,
    Window, question, text,
};
use eco_protocol::craft::{CARDS_CLOSED, Levels, Offer, SLOTS_CLOSED, add_slot, make_card};
use eco_protocol::item::{Item, TRANSFORMED};
use std::collections::HashMap;

const SLOTS: u16 = 0x164E;
const CARDS: u16 = 0x1662;
/// Not numbers of the client: it has the one of the first window here too, and none for the question.
const RESULT: u16 = 0x164F;
const ASK: u16 = 0x1650;
const CASTING: u16 = 0x1651;
pub const WINDOWS: [u16; 5] = [SLOTS, CARDS, RESULT, ASK, CASTING];

const BARS: [u16; 3] = [0x61, 0x62, 0x63];
/// Clicks on a row give its list above these bits.
const LIST: u32 = 16;

const CAST_SECONDS: f32 = 1.5;
/// Different here: the client would wait for ever with its window hidden.
const ANSWER_SECONDS: f32 = 10.0;
/// More for the experience of a backpack.
const MORE: i32 = 65;
const CERTAIN: u32 = 10_000;
const MOST_SLOTS: usize = 10;
/// Of a necklace.
const NECK: u8 = 0x39;
const NECK_SLOTS: usize = 5;
/// How many cards of each rank make a better one (`0xb0a0c0`).
const NEEDED: [u32; 4] = [10, 2, 2, 2];

const HEAD: u32 = 0xFF5A_280F;
const RED: u32 = 0xFFFF_0033;
const BLUE: u32 = 0xFF00_99FF;
/// Numbers of cards: what comes and what goes.
const GAIN: u32 = 0xFF53_9BFF;
const LOSS: u32 = 0xFFFF_3C64;
const LOST: u32 = 0x80FF_FFFF;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    Slots,
    Cards,
}

pub enum Used {
    Deed(Deed),
    /// The figure begins, and stops.
    Begin,
    End,
    /// A message box.
    Say(String),
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct Choice {
    /// Number of an item, or the kind of a card.
    item: Option<u32>,
    material: Option<u32>,
    /// Kinds that help.
    helps: [Option<u32>; 2],
}

/// What went into it.
struct Tried {
    kind: u32,
    look: u32,
    next: u32,
    slots: usize,
    fail: u8,
}

enum Stage {
    Choosing,
    /// Seconds.
    Casting(f32),
    Waiting(f32),
}

pub struct Refine {
    what: What,
    price: u32,
    bonus: bool,
    rate: u16,
    items: Vec<u32>,
    kinds: Vec<u32>,
    choice: Choice,
    stage: Stage,
    tried: Option<Tried>,
    /// How it went, as long as that shows.
    went: Option<bool>,
    /// The server has nothing more to do with it.
    over: bool,
}

impl What {
    fn window(self) -> u16 {
        match self {
            Self::Slots => SLOTS,
            Self::Cards => CARDS,
        }
    }

    fn key(self, name: &str) -> String {
        match self {
            Self::Slots => format!("GAME_IRIS_CARD_EXTENSION_{name}"),
            Self::Cards => format!("GAME_IRIS_CARD_ASSEMBLE_{name}"),
        }
    }

    fn helps(self, tables: &Tables) -> &HashMap<u32, Help> {
        match self {
            Self::Slots => &tables.making.slots,
            Self::Cards => &tables.making.card_helps,
        }
    }

    fn closed(self) -> Deed {
        Deed::Send(match self {
            Self::Slots => SLOTS_CLOSED.to_vec(),
            Self::Cards => CARDS_CLOSED.to_vec(),
        })
    }
}

/// Two that help must be of another part, and nothing is saved that is certain.
fn together(a: &Help, b: &Help, step: usize) -> bool {
    let certain = |raise: &Help, save: &Help| {
        raise.part == Part::Raise && raise.rate(step) == CERTAIN && save.part == Part::Save
    };
    a.part != b.part && !certain(a, b) && !certain(b, a)
}

fn level(kind: u32, tables: &Tables) -> i32 {
    tables.items.get(&kind).map_or(0, |i| i.column(LEVEL))
}

/// A text with a number in another colour. It breaks before the letter that would pass `width` (`0x992ac0`, `0x9934b0`).
fn numbered(
    painter: &Painter,
    font: Font,
    (left, mut y): (i32, i32),
    width: i32,
    line: &str,
    (number, color): (u32, u32),
) -> Vec<Art> {
    let parts = match line.split_once("{NUM}") {
        Some((before, after)) => vec![
            (before.to_owned(), BROWN),
            (number.to_string(), color),
            (after.to_owned(), BROWN),
        ],
        None => vec![(line.to_owned(), BROWN)],
    };
    let letters = painter.font(font);
    let (mut texts, mut x) = (Vec::new(), left);
    for (part, color) in parts {
        let mut row = (x, y, String::new());
        let mut put = |(x, y, text)| texts.push(Art::Text(font, (x, y), text, color, false));
        for c in part.chars() {
            let advance = letters.advance(c);
            if x > left && x - left + advance > width {
                (x, y) = (left, y + letters.line());
                put(std::mem::replace(&mut row, (x, y, String::new())));
            }
            x += advance;
            row.2.push(c);
        }
        put(row);
    }
    texts
}

impl Refine {
    /// Opens the window, or fills it again with the same choice. Nothing to work on closes it (`0x7251b0`).
    pub fn open(
        old: &mut Option<Self>,
        what: What,
        offer: Offer,
        desktop: &mut Desktop,
        shelf: &Shelf,
    ) -> Vec<Used> {
        let mut used = Vec::new();
        if old.as_ref().is_some_and(|o| o.what != what) {
            used = Self::close(old, desktop);
        }
        let tables = shelf.tables;
        let helps = what.helps(tables);
        let (mut items, mut kinds) = (Vec::new(), Vec::new());
        for item in offer.items.iter().filter_map(|id| shelf.bag.get(*id)) {
            match what {
                _ if helps.contains_key(&item.kind) => kinds.push(item.kind),
                What::Slots => items.extend(fits(item, tables).then_some(item.id)),
                What::Cards => {
                    let card = tables.making.cards.get(&item.kind);
                    if card.is_some_and(|c| c.next != 0) && !items.contains(&item.kind) {
                        items.push(item.kind);
                    }
                }
            }
        }
        kinds.sort_unstable();
        kinds.dedup();
        if items.is_empty() {
            // How it went stays until it was read, and then all closes.
            if let Some(refine) = old.as_mut().filter(|o| o.went.is_some()) {
                (refine.items, refine.kinds, refine.over) = (items, kinds, true);
                return used;
            }
            if old.is_none() {
                used.push(Used::Deed(what.closed()));
            }
            used.extend(Self::close(old, desktop));
            return used;
        }
        let bonus = offer.bonus;
        let new = Self {
            what,
            price: offer.price,
            bonus,
            rate: offer.rate,
            items,
            kinds,
            choice: Choice::default(),
            stage: Stage::Choosing,
            tried: None,
            went: None,
            over: false,
        };
        let size = (701, 545 + if bonus { MORE } else { 0 });
        if let Some(refine) = old {
            let before = refine.choice;
            // How it went may still show.
            (refine.items, refine.kinds) = (new.items, new.kinds);
            (refine.price, refine.bonus, refine.rate) = (new.price, bonus, new.rate);
            refine.choice = Choice::default();
            refine.over = false;
            if let Some(window) = desktop.window(what.window()) {
                window.size = size;
            }
            refine.again(before, shelf);
            return used;
        }
        let (w, h) = desktop.size;
        desktop.open(Window {
            id: what.window(),
            at: ((w - size.0) / 2, (h - size.1) / 2),
            size,
            title: Some(shelf.texts.get(&what.key("TITLE2")).to_owned()),
            ..Default::default()
        });
        *old = Some(new);
        used
    }

    /// The same choice, as far as it is still there (`0x727e70`).
    fn again(&mut self, before: Choice, shelf: &Shelf) {
        let Some(item) = before.item.filter(|i| self.items.contains(i)) else {
            return;
        };
        self.choose(0, item, shelf);
        if let Some(material) = before
            .material
            .filter(|m| self.materials(shelf).contains(m))
        {
            self.choose(1, material, shelf);
        }
        // The one that was chosen last comes first.
        for help in before.helps.into_iter().rev().flatten() {
            if self.supports(shelf).contains(&help) {
                self.choose(2, help, shelf);
            }
        }
    }

    pub fn close(this: &mut Option<Self>, desktop: &mut Desktop) -> Vec<Used> {
        let Some(refine) = this.take() else {
            return Vec::new();
        };
        for window in [refine.what.window(), RESULT, ASK, CASTING] {
            desktop.close(window);
        }
        vec![Used::End, Used::Deed(refine.what.closed())]
    }

    /// Kind and look of what is chosen, and how many slots it has or which rank.
    fn chosen(&self, shelf: &Shelf) -> Option<(u32, u32, usize)> {
        let id = self.choice.item?;
        match self.what {
            What::Slots => {
                let item = shelf.bag.get(id)?;
                Some((item.kind, item.look, slots(item, shelf.tables)))
            }
            What::Cards => Some((id, 0, shelf.tables.making.cards.get(&id)?.rank)),
        }
    }

    fn materials(&self, shelf: &Shelf) -> Vec<u32> {
        let Some((kind, ..)) = self.chosen(shelf) else {
            return Vec::new();
        };
        let level = level(kind, shelf.tables);
        self.with(shelf, |h| {
            h.part == Part::Material && (h.levels.0..=h.levels.1).contains(&level)
        })
    }

    fn supports(&self, shelf: &Shelf) -> Vec<u32> {
        let Some((.., step)) = self.chosen(shelf) else {
            return Vec::new();
        };
        if self.what == What::Slots && self.choice.material.is_none() {
            return Vec::new();
        }
        self.with(shelf, |h| {
            h.part == Part::Save || h.part == Part::Raise && h.rate(step) > 0
        })
    }

    fn rows(&self, list: usize, shelf: &Shelf) -> Vec<u32> {
        match list {
            0 => self.items.clone(),
            1 => self.materials(shelf),
            2 => self.supports(shelf),
            _ => Vec::new(),
        }
    }

    /// What is in a row of the lists, for the window about items (`0x6852a0`).
    pub fn item(&self, id: u32, shelf: &Shelf) -> Option<Item> {
        let (list, n) = ((id >> LIST) as usize, (id & 0xFFFF) as usize);
        let id = match (list, n) {
            (3, 0) => self.choice.item?,
            (3, 1) => self.second(shelf)?,
            (3, n) => (*self.choice.helps.get(n - 2)?)?,
            _ => *self.rows(list, shelf).get(n)?,
        };
        let numbered = self.what == What::Slots && (list == 0 || (list, n) == (3, 0));
        match numbered {
            true => shelf.bag.get(id).cloned(),
            false => Some(as_new(id, shelf.tables)),
        }
    }

    /// The material, or what comes of the card.
    fn second(&self, shelf: &Shelf) -> Option<u32> {
        match self.what {
            What::Slots => self.choice.material,
            What::Cards => Some(shelf.tables.making.cards.get(&self.choice.item?)?.next),
        }
    }

    fn with(&self, shelf: &Shelf, fits: impl Fn(&Help) -> bool) -> Vec<u32> {
        let helps = self.what.helps(shelf.tables);
        let kinds = self.kinds.iter().copied();
        kinds.filter(|k| helps.get(k).is_some_and(&fits)).collect()
    }

    /// A row of the items, the materials or what helps.
    fn choose(&mut self, list: usize, id: u32, shelf: &Shelf) {
        let choice = &mut self.choice;
        match list {
            0 if choice.item != Some(id) => {
                *choice = Choice {
                    item: Some(id),
                    ..Default::default()
                };
                self.choice.material = self.materials(shelf).first().copied();
            }
            1 if choice.material != Some(id) => {
                (choice.material, choice.helps) = (Some(id), [None; 2]);
            }
            2 if choice.helps[0] != Some(id) => {
                let step = self.chosen(shelf).map_or(0, |c| c.2);
                let helps = self.what.helps(shelf.tables);
                let goes = |other: &u32| together(&helps[other], &helps[&id], step);
                let kept = self.choice.helps.into_iter().flatten().find(goes);
                self.choice.helps = [Some(id), kept];
            }
            _ => {}
        }
    }

    /// Two clicks on something that is chosen: the item, the material, or one that helps.
    fn take_back(&mut self, n: usize) {
        let choice = &mut self.choice;
        match (n, self.what) {
            (2, _) => choice.helps = [choice.helps[1], None],
            (3, _) => choice.helps[1] = None,
            (1, What::Slots) => (choice.material, choice.helps) = (None, [None; 2]),
            _ => *choice = Choice::default(),
        }
    }

    /// What happens if it fails: 0 and 1 the item is lost, 2 it is saved, 3 it cannot fail.
    fn fail(&self, shelf: &Shelf) -> u8 {
        let step = self.chosen(shelf).map_or(0, |c| c.2);
        let helps = self.what.helps(shelf.tables);
        let fail = |kind: u32| match helps.get(&kind) {
            Some(help) if help.rate(step) == CERTAIN => 3,
            Some(help) if help.part == Part::Save => 2,
            Some(_) => 1,
            None => 0,
        };
        let all = self.choice.helps.into_iter().flatten();
        all.map(fail).max().unwrap_or(0)
    }

    fn ready(&self) -> bool {
        self.choice.item.is_some() && (self.what == What::Cards || self.choice.material.is_some())
    }

    /// The bar over the player begins (`0x728b80`).
    fn begin(&mut self, desktop: &mut Desktop, shelf: &Shelf) -> Vec<Used> {
        let Some((kind, look, step)) = self.chosen(shelf).filter(|_| self.ready()) else {
            return Vec::new();
        };
        self.tried = Some(Tried {
            kind,
            look,
            next: shelf.tables.making.cards.get(&kind).map_or(0, |c| c.next),
            slots: step,
            fail: self.fail(shelf),
        });
        self.stage = Stage::Casting(0.0);
        desktop.hide(self.what.window());
        let (w, h) = desktop.size;
        desktop.open(Window {
            id: CASTING,
            at: ((w - 300) / 2, (h - 120) / 2 + 150),
            size: (300, 120),
            bare: true,
            ..Default::default()
        });
        vec![Used::Begin]
    }

    fn packet(&self, own: Levels, tables: &Tables) -> Vec<u8> {
        let helps = self.what.helps(tables);
        let of = |part| {
            let mut all = self.choice.helps.into_iter().flatten();
            all.find(|k| helps.get(k).is_some_and(|h| h.part == part))
        };
        let [raise, save] = [Part::Raise, Part::Save].map(|part| of(part).unwrap_or(0));
        let item = self.choice.item.unwrap_or(0);
        match self.what {
            What::Slots => add_slot(item, self.choice.material.unwrap_or(0), raise, save, own),
            What::Cards => make_card(item, raise, save, own),
        }
    }

    /// `levels`: of the player, base and job.
    pub fn update(
        this: &mut Option<Self>,
        dt: f32,
        levels: (u8, u8),
        desktop: &mut Desktop,
        shelf: &Shelf,
    ) -> Vec<Used> {
        let own = |id: u16| WINDOWS.contains(&id);
        desktop.dropped.take_if(|d| own(d.from));
        let once = desktop.once.take_if(|(window, _)| own(*window));
        let twice = desktop.twice.take_if(|(window, _)| own(*window));
        let Some(refine) = this else {
            return Vec::new();
        };
        let row = |id: u32| ((id >> LIST) as usize, (id & 0xFFFF) as usize);
        let id = refine.what.window();
        if let Some((_, id)) = once.filter(|(window, _)| *window == id) {
            let (list, n) = row(id);
            if let Some(id) = refine.rows(list, shelf).get(n) {
                refine.choose(list, *id, shelf);
            }
        }
        match twice.map(|(_, id)| row(id)) {
            // Below the lists are the four that are chosen.
            Some((3, n)) => refine.take_back(n),
            Some((list, n)) => {
                let back = match list {
                    0 => 0,
                    1 => 1,
                    _ => {
                        let kind = refine.supports(shelf).get(n).copied();
                        2 + usize::from(kind.is_some() && refine.choice.helps[1] == kind)
                    }
                };
                refine.take_back(back);
            }
            None => {}
        }
        match &mut refine.stage {
            Stage::Choosing => {}
            Stage::Casting(t) => {
                *t += dt;
                if *t >= CAST_SECONDS {
                    refine.stage = Stage::Waiting(0.0);
                    desktop.close(CASTING);
                    // TODO: 100 for the own backpack, as without one; the client looks for something worn of a kind that
                    // the item tables do not have (`0x8e4470`).
                    let own = (levels.0, levels.1, 100, refine.rate);
                    let packet = refine.packet(own, shelf.tables);
                    return vec![Used::End, Used::Deed(Deed::Send(packet))];
                }
            }
            Stage::Waiting(t) => {
                *t += dt;
                if *t >= ANSWER_SECONDS {
                    refine.stage = Stage::Choosing;
                    desktop.show(id);
                }
            }
        }
        Vec::new()
    }

    /// The server says how it went (`0x7277a0`, `0x7242b0`).
    pub fn answer(
        this: &mut Option<Self>,
        (what, result, rate): (What, i8, u16),
        desktop: &mut Desktop,
        shelf: &Shelf,
    ) -> Vec<Used> {
        let Some(refine) = this.as_mut().filter(|r| r.what == what) else {
            return Vec::new();
        };
        refine.stage = Stage::Choosing;
        desktop.close(CASTING);
        let say = |name: &str| shelf.texts.get(&what.key(name)).to_owned();
        let line = |line| Used::Deed(Deed::Line(line));
        match (result, &refine.tried) {
            (0 | 1, Some(tried)) => {
                let well = result == 1;
                let how = say(if well { "OK" } else { "ERR0" });
                let item = title(tried.kind, shelf.tables, shelf.texts);
                refine.went = Some(well);
                // Different here: the client leaves its window open, but Lumeris hears nothing more from it.
                refine.over = !well && (what == What::Cards || tried.fail < 2);
                let (w, h) = desktop.size;
                desktop.close(RESULT);
                desktop.open(Window {
                    id: RESULT,
                    plain: true,
                    at: ((w - 300) / 2, (h - 230) / 2),
                    size: (300, 230),
                    ..Default::default()
                });
                vec![Used::End, line(item + &how)]
            }
            (-6, _) => {
                refine.rate = rate;
                desktop.show(what.window());
                let box_text = say("ERR6_DLG").replace("$r", "\n");
                vec![Used::End, line(say("ERR6")), Used::Say(box_text)]
            }
            (-5..=-1, _) => {
                let why = say(&format!("ERR{}", -result));
                let mut used = Self::close(this, desktop);
                used.extend([line(why.clone()), Used::Say(why)]);
                used
            }
            _ => {
                desktop.show(what.window());
                vec![Used::End]
            }
        }
    }

    pub fn command(
        this: &mut Option<Self>,
        (window, control): Command,
        desktop: &mut Desktop,
        shelf: &Shelf,
        text: &Text,
    ) -> Vec<Used> {
        let Some(refine) = this else {
            return Vec::new();
        };
        match (window, control) {
            (RESULT, _) => {
                desktop.close(RESULT);
                refine.went = None;
                if refine.over {
                    return Self::close(this, desktop);
                }
                desktop.show(refine.what.window());
            }
            (ASK, OK) => {
                desktop.close(ASK);
                return refine.begin(desktop, shelf);
            }
            (ASK, _) => desktop.close(ASK),
            (_, OK) if refine.choice.helps[0].is_none() => {
                let ask = shelf.texts.get(&refine.what.key("MSGBOX_NOSUPPORT"));
                desktop.open(question(ASK, ask, text, desktop.size));
            }
            (_, OK) => return refine.begin(desktop, shelf),
            // Only the choice goes at first (`0x726e60`).
            _ if refine.choice.item.is_some() => refine.choice = Choice::default(),
            _ => return Self::close(this, desktop),
        }
        Vec::new()
    }

    pub fn prepare(
        &mut self,
        levels: (u8, u8),
        desktop: &mut Desktop,
        shelf: &mut Shelf,
        painter: &Painter,
    ) {
        // It may be gone.
        if matches!(self.stage, Stage::Choosing)
            && self.went.is_none()
            && self.chosen(shelf).is_none()
        {
            self.choice = Choice::default();
        }
        if let (Some(window), Stage::Casting(t)) = (desktop.window(CASTING), &self.stage) {
            // Where the text and the bar are is a guess.
            let words = shelf.texts.get(&self.what.key("CAST_MSG"));
            let at = [0, 30, 300, 20];
            let bar = [118, 56, 182, 64];
            let share = (64.0 * t / CAST_SECONDS) as i32;
            let full = [118, 58, 118 + share.min(64), 62];
            window.art = vec![
                text(painter, at, Font::Usual, words, u32::MAX, At::Middle),
                Art::Faded(Sprite(Sheet::Part20, [0, 168, 64, 8]), bar, 0x80FF_FFFF),
                Art::Stretch(Sprite(Sheet::Frames, [72, 96, 6, 4]), full),
            ];
        }
        if let Some((window, well)) = desktop.window(RESULT).zip(self.went) {
            self.result(window, well, shelf, painter);
        }
        let id = self.what.window();
        let active = desktop.active() == Some(id);
        if let Some(window) = desktop.window(id) {
            self.fill(window, active, levels, shelf, painter);
        }
    }

    fn result(&self, window: &mut Window, well: bool, shelf: &mut Shelf, painter: &Painter) {
        let Some(tried) = &self.tried else { return };
        let better = well && self.what == What::Cards;
        let kind = if better { tried.next } else { tried.kind };
        let mut item = as_new(kind, shelf.tables);
        item.look = tried.look;
        let mut slot = shelf.slot(&item, false);
        if let (false, 0 | 1, Some(picture)) = (well, tried.fail, &mut slot.picture) {
            picture.2 = LOST;
        }
        let texts = shelf.texts;
        let mut art = Vec::new();
        icon(&mut slot, (132, 30), &mut art);
        let name = title(kind, shelf.tables, texts);
        let put = |at, line: &str, color, how| text(painter, at, Font::Small, line, color, how);
        art.push(put([12, 70, 280, 20], &name, BROWN, At::Middle));
        let (how, color) = if well {
            ("RESULT_OK", BLUE)
        } else {
            ("RESULT_NG", RED)
        };
        let how = texts.get(&self.what.key(how));
        art.push(put([12, 95, 280, 20], how, color, At::Middle));
        if !well {
            let why = texts.get(&self.what.key(&format!("RESULT_FAIL_{}", tried.fail.min(2))));
            for (i, line) in lines(why).enumerate() {
                let at = [55, 120 + 14 * i as i32, 210, 14];
                art.push(put(at, line, BROWN, At::Middle));
            }
        } else if self.what == What::Slots {
            for (x, line) in [
                (65, texts.get("GAME_ITEM_STATUS_21")),
                (165, &more(tried.slots, texts)),
            ] {
                art.push(Art::Text(
                    Font::Small,
                    (x, 120),
                    line.to_owned(),
                    BROWN,
                    false,
                ));
            }
        }
        window.art = art;
        let ok = Control::button(OK, [125, 200, 56, 16], Sheet::Buttons, (0, 0));
        window.refill(vec![ok]);
    }

    fn fill(
        &self,
        window: &mut Window,
        active: bool,
        levels: (u8, u8),
        shelf: &mut Shelf,
        painter: &Painter,
    ) {
        let (what, texts, tables) = (self.what, shelf.texts, shelf.tables);
        let say = |name: &str| texts.get(&what.key(name)).to_owned();
        let down = if self.bonus { MORE } else { 0 };
        let step = self.chosen(shelf).map_or(0, |c| c.2);
        // Each list with its place, its bar and its head.
        let lists = match what {
            What::Slots => vec![
                (self.items.clone(), 10, 200, 0, "BASEITEM"),
                (self.materials(shelf), 240, 200, 1, "MAT"),
                (self.supports(shelf), 470, 200, 2, "SUPPORT"),
            ],
            What::Cards => vec![
                (self.items.clone(), 10, 315, 0, "BASEITEM"),
                (self.supports(shelf), 355, 315, 2, "SUPPORT"),
            ],
        };
        let mut art = Vec::new();
        let field = |art: &mut Vec<Art>, [x, y, w, h]: [i32; 4]| {
            art.push(Art::Light([x, y, x + w, y + h]));
        };
        for (_, x, width, ..) in &lists {
            field(&mut art, [x - 5, 20, width + 31, 21]);
            field(&mut art, [x - 5, 40, width + 31, 251]);
        }
        for x in [5, 350] {
            field(&mut art, [x, 290, 346, 21]);
            field(&mut art, [x, 310, 346, 171]);
        }
        if self.bonus {
            field(&mut art, [5, 480, 691, 21]);
            field(&mut art, [5, 500, 691, 46]);
        }
        let line = Sprite(Sheet::Frames, [16, 84, 16, 16]);
        art.push(Art::Stretch(line, [0, 480 + down, 701, 496 + down]));
        let put = |x, y, font, words: &str, color| {
            text(painter, [x, y, 0, 0], font, words, color, At::Left)
        };
        let (usual, small) = (Font::Usual, Font::Small);
        art.push(put(10, 290, usual, &say("SELECT"), HEAD));
        art.push(put(355, 290, usual, &say("AFTER"), HEAD));
        art.push(put(10, 482 + down, usual, &say("WARNING_CANCEL"), RED));
        let chosen = self.chosen(shelf);
        let price = match (what, chosen) {
            _ if self.price == 0 => None,
            (What::Slots, None) => None,
            (What::Slots, Some((kind, ..))) => {
                Some(i64::from(self.price) * i64::from(level(kind, tables)))
            }
            (What::Cards, _) => Some(self.price.into()),
        };
        let warning = match price {
            Some(price) => say("WARNING2").replace("%d", &price.to_string()),
            None => say("WARNING"),
        };
        art.push(put(10, 502 + down, usual, &warning, RED));
        art.push(put(350, 310, small, &say("SUCCESS"), HEAD));
        art.push(put(350, 410, small, &say("FAIL"), HEAD));
        let fail = say(&format!("FAIL_{}", self.fail(shelf)));
        for (i, line) in lines(&fail).enumerate() {
            art.push(put(350, 430 + 14 * i as i32, small, line, BROWN));
        }
        match (what, chosen) {
            (What::Slots, Some((.., slots))) if self.choice.material.is_some() => {
                let count = more(slots, texts);
                for (x, line) in [(355, texts.get("GAME_ITEM_STATUS_21")), (455, &count)] {
                    art.push(Art::Text(small, (x, 335), line.to_owned(), BROWN, false));
                }
            }
            (What::Cards, Some((kind, _, rank))) => {
                let next = tables.making.cards.get(&kind).map_or(0, |c| c.next);
                let need = NEEDED.get(rank).copied().unwrap_or(0);
                for (y, name, kind, number) in [
                    (335, "USE_NUM", kind, (need, LOSS)),
                    (355, "GET_NUM", next, (1, GAIN)),
                ] {
                    let line = say(name).replace("%s", &title(kind, tables, texts));
                    art.extend(numbered(painter, small, (355, y), i32::MAX, &line, number));
                }
            }
            _ => {}
        }
        if self.bonus {
            self.fill_bonus(&mut art, levels, shelf, &put);
        }

        let button =
            |id, x, u| Control::button(id, [x, 520 + down, 56, 16], Sheet::Buttons, (u, 0));
        let mut controls = vec![
            button(OK, 222, 0).when(self.ready()),
            button(CANCEL, 422, 56),
            cross(701),
        ];
        let choice = self.choice;
        let helps = what.helps(tables);
        for (n, (rows, x, width, list, head)) in lists.into_iter().enumerate() {
            art.push(put(x, 20, usual, &say(head), HEAD));
            let first = window.scrolled(BARS[n]);
            let bar = (BARS[n], x + width + 5);
            let shown = List {
                at: [x, 45, width, 240],
                rows: rows.len(),
                first,
                shift: 2,
                bar,
                active,
            };
            let is_chosen = |row: usize| {
                let id = Some(rows[row]);
                match list {
                    0 => id == choice.item,
                    1 => id == choice.material,
                    _ => choice.helps.contains(&id),
                }
            };
            let line = |row: usize| {
                let id = rows[row];
                let own = shelf
                    .bag
                    .get(id)
                    .filter(|_| what == What::Slots && list == 0);
                let item = own.cloned().unwrap_or_else(|| as_new(id, tables));
                let goes = |other: u32| together(&helps[&other], &helps[&id], step);
                Line {
                    id: list << LIST | row as u32,
                    slot: shelf.slot(&item, true),
                    name: name(&item, tables, texts),
                    color: BROWN,
                    dim: list == 2
                        && !choice.helps.contains(&Some(id))
                        && !choice.helps.into_iter().flatten().all(goes),
                }
            };
            let out = (&mut art, &mut controls);
            shown.fill(out, painter, is_chosen, line);
        }
        self.fill_chosen(&mut art, &mut controls, shelf, painter);
        window.art = art;
        window.refill(controls);
    }

    /// The four places for what is chosen.
    fn fill_chosen(
        &self,
        art: &mut Vec<Art>,
        controls: &mut Vec<Control>,
        shelf: &mut Shelf,
        painter: &Painter,
    ) {
        let (what, tables, texts) = (self.what, shelf.tables, shelf.texts);
        let Some((kind, look, step)) = self.chosen(shelf) else {
            return;
        };
        let [third, fourth] = self.choice.helps;
        for (n, kind) in [Some(kind), self.second(shelf), third, fourth]
            .into_iter()
            .enumerate()
        {
            let Some(kind) = kind else { continue };
            let mut item = as_new(kind, tables);
            item.look = if n == 0 { look } else { 0 };
            let mut slot = shelf.slot(&item, true);
            let y = 316 + 40 * n as i32;
            icon(&mut slot, (10, y), art);
            let words = match what {
                What::Slots => n,
                What::Cards => n.min(2),
            };
            let words = texts.get(&what.key(&format!("SELECT_{words}")));
            let words = words.replace("%s", &title(kind, tables, texts));
            let need = NEEDED.get(step).copied().unwrap_or(0);
            art.extend(numbered(
                painter,
                Font::Usual,
                (54, y + 4),
                292,
                &words,
                (need, GAIN),
            ));
            controls.push(Control {
                id: 0,
                rect: [10, y, 46, y + 36],
                kind: Kind::Slot(Slot {
                    item: Some(3 << LIST | n as u32),
                    ..slot
                }),
            });
        }
    }

    /// What a backpack gives for it. `rate`: in percent, less 100 for the own one.
    fn fill_bonus(
        &self,
        art: &mut Vec<Art>,
        levels: (u8, u8),
        shelf: &Shelf,
        put: &dyn Fn(i32, i32, Font, &str, u32) -> Art,
    ) {
        let (what, tables) = (self.what, shelf.tables);
        let say = |name: &str| shelf.texts.get(&what.key(name)).to_owned();
        art.push(put(10, 485, Font::Usual, &say("BP"), HEAD));
        let part = |exp: [u32; 2]| exp.map(|e| u64::from(e) * u64::from(self.rate) / 100);
        let chosen = self.chosen(shelf);
        if what == What::Cards {
            let card = chosen.and_then(|c| tables.making.cards.get(&c.0));
            if let Some(card) = card {
                let [base, job] = part(tables.making.card_exp(card, levels));
                let line = say("BP_EXP").replacen("%d", &base.to_string(), 1);
                let line = line.replacen("%d", &job.to_string(), 1);
                art.push(put(270, 505, Font::Small, &line, BROWN));
            }
            return;
        }
        art.push(put(270, 502, Font::Small, &say("BP_EXP"), BROWN));
        if let Some((kind, _, slots)) = chosen {
            let item = level(kind, tables).max(0) as u32;
            let (exp, other) = tables.making.slot_exp(slots, item, levels);
            let ([base, job], color) = (part(exp), if other { RED } else { BROWN });
            let line = format!("+ {base} / {job}");
            art.push(put(390, 502, Font::Small, &line, color));
            if other {
                let warning = say("BP_WARNING").replace("$r", " ");
                art.push(put(10, 525, Font::Small, &warning, RED));
            }
        }
    }
}

/// As many as the server counts from.
fn slots(item: &Item, tables: &Tables) -> usize {
    let row = tables.items.get(&item.kind);
    row.map_or(item.slots.into(), |r| item_more::slots(item, r))
}

/// Whether one more slot can be added (`0x727bc0`).
fn fits(item: &Item, tables: &Tables) -> bool {
    let row = tables.items.get(&item.kind);
    let most = match row.map_or(0, |r| r.class) {
        NECK => NECK_SLOTS,
        _ => MOST_SLOTS,
    };
    item.flags & TRANSFORMED == 0 && slots(item, tables) < most
}

fn more(slots: usize, texts: &crate::info::Texts) -> String {
    let text = texts.get("GAME_REINFORCE_COUNT_NUM");
    let text = text.replacen("%d", &slots.to_string(), 1);
    text.replacen("%d", &(slots + 1).to_string(), 1)
}

/// One of the texts has its mark for a new line only by half.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split("$r").flat_map(|part| part.split('$'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bag::Bag;
    use crate::info::Texts;
    use std::path::Path;

    /// The crystals for the lowest items and the next, what raises the chance by 5 or to certain, and what saves the item.
    const LOW: u32 = 10_073_000;
    const NEXT: u32 = 10_073_100;
    const RAISE: u32 = 16_001_400;
    const SURE: u32 = 16_022_400;
    const SAVE: u32 = 16_001_500;

    fn with(items: impl FnOnce(&Tables) -> Vec<(u32, u32)>, test: impl FnOnce(&mut Shelf, Offer)) {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let loader = crate::actor::Loader::start(data.to_owned());
        let mut bag = Bag::default();
        let items = items(&tables);
        bag.items = items
            .iter()
            .map(|&(id, kind)| Item {
                id,
                place: 2,
                ..as_new(kind, &tables)
            })
            .collect();
        let offer = Offer {
            items: items.iter().map(|i| i.0).collect(),
            price: 0,
            bonus: false,
            rate: 100,
        };
        let shelf = &mut Shelf {
            bag: &bag,
            stock: &mut Default::default(),
            tables: &tables,
            texts: &texts,
            loader: &loader,
            wearer: Default::default(),
        };
        test(shelf, offer);
    }

    fn packets(used: Vec<Used>) -> Vec<Vec<u8>> {
        let sent = used.into_iter().filter_map(|u| match u {
            Used::Deed(Deed::Send(packet)) => Some(packet),
            _ => None,
        });
        sent.collect()
    }

    #[test]
    fn a_slot_is_added() {
        let all = |tables: &Tables| {
            let items = tables.items.iter();
            let mut low =
                items.filter(|(_, i)| i.class == 0x5D && (1..=30).contains(&i.column(LEVEL)));
            let sword = *low.next().unwrap().0;
            vec![
                (9, SAVE),
                (8, SURE),
                (7, RAISE),
                (6, NEXT),
                (5, LOW),
                (4, sword),
            ]
        };
        with(all, |shelf, offer| {
            let (mut this, mut desktop) = (None, Desktop::default());
            let used = Refine::open(&mut this, What::Slots, offer.clone(), &mut desktop, shelf);
            assert!(used.is_empty() && desktop.window(SLOTS).is_some());
            let refine = this.as_mut().unwrap();
            assert!(!refine.ready());
            refine.choose(0, 4, shelf);
            assert_eq!(refine.materials(shelf), [LOW]);
            assert!(refine.ready());
            // The server names none for a new item, and counts from the table.
            let mut items = shelf.tables.items.iter();
            let (kind, row) = items.find(|(_, i)| i.column(23) > 0).unwrap();
            let new = as_new(*kind, shelf.tables);
            assert_eq!(slots(&new, shelf.tables), row.column(23) as usize);
            assert_eq!(refine.supports(shelf), [RAISE, SAVE, SURE]);
            assert_eq!(refine.item(0, shelf).unwrap().id, 4);
            assert_eq!(refine.item(2 << LIST | 1, shelf).unwrap().kind, SAVE);
            assert_eq!(refine.item(3 << LIST | 1, shelf).unwrap().kind, LOW);
            assert!(refine.item(2 << LIST | 9, shelf).is_none());
            // One of each kind, but nothing is saved that cannot fail.
            refine.choose(2, SAVE, shelf);
            refine.choose(2, RAISE, shelf);
            assert_eq!(refine.choice.helps, [Some(RAISE), Some(SAVE)]);
            assert_eq!(refine.fail(shelf), 2);
            refine.choose(2, SURE, shelf);
            assert_eq!(
                (refine.choice.helps, refine.fail(shelf)),
                ([Some(SURE), None], 3)
            );
            refine.take_back(2);
            refine.choose(2, RAISE, shelf);
            assert_eq!(refine.fail(shelf), 1);

            let ok = (SLOTS, OK);
            let text = Text::open(14).unwrap();
            Refine::command(&mut this, ok, &mut desktop, shelf, &text);
            assert!(desktop.window(SLOTS).unwrap().hidden);
            let wait = |this: &mut _, desktop: &mut _, dt| {
                packets(Refine::update(this, dt, (30, 20), desktop, shelf))
            };
            assert!(wait(&mut this, &mut desktop, 1.0).is_empty());
            let own = (30, 20, 100, 100);
            let sent = wait(&mut this, &mut desktop, 1.0);
            assert_eq!(sent, [add_slot(4, LOW, RAISE, 0, own)]);
            // No answer: it comes back.
            wait(&mut this, &mut desktop, 11.0);
            assert!(!desktop.window(SLOTS).unwrap().hidden);

            // Well, and the server offers it again.
            Refine::command(&mut this, ok, &mut desktop, shelf, &text);
            Refine::answer(&mut this, (What::Slots, 1, 100), &mut desktop, shelf);
            Refine::open(&mut this, What::Slots, offer.clone(), &mut desktop, shelf);
            assert!(desktop.window(SLOTS).unwrap().hidden);
            assert_eq!(this.as_ref().unwrap().choice.helps, [Some(RAISE), None]);
            Refine::command(&mut this, (RESULT, OK), &mut desktop, shelf, &text);
            assert!(!desktop.window(SLOTS).unwrap().hidden);

            // Another chance: it only says so, and the window is back.
            Refine::command(&mut this, ok, &mut desktop, shelf, &text);
            let used = Refine::answer(&mut this, (What::Slots, -6, 90), &mut desktop, shelf);
            assert!(used.iter().any(|u| matches!(u, Used::Say(_))) && packets(used).is_empty());
            assert_eq!(this.as_ref().unwrap().rate, 90);
            assert!(!desktop.window(SLOTS).unwrap().hidden);

            // Well, and nothing is left to work on: how it went still shows.
            let nothing = Offer {
                items: Vec::new(),
                ..offer.clone()
            };
            Refine::command(&mut this, ok, &mut desktop, shelf, &text);
            Refine::answer(&mut this, (What::Slots, 1, 100), &mut desktop, shelf);
            let used = Refine::open(&mut this, What::Slots, nothing, &mut desktop, shelf);
            assert!(used.is_empty() && desktop.window(RESULT).is_some());
            let used = Refine::command(&mut this, (RESULT, OK), &mut desktop, shelf, &text);
            assert_eq!(packets(used), [SLOTS_CLOSED.to_vec()]);
            assert!(this.is_none());
            Refine::open(&mut this, What::Slots, offer.clone(), &mut desktop, shelf);
            let refine = this.as_mut().unwrap();
            refine.choose(0, 4, shelf);
            refine.choose(2, RAISE, shelf);

            // Not well, and nothing has saved it.
            Refine::command(&mut this, ok, &mut desktop, shelf, &text);
            Refine::answer(&mut this, (What::Slots, 0, 100), &mut desktop, shelf);
            let used = Refine::command(&mut this, (RESULT, OK), &mut desktop, shelf, &text);
            assert_eq!(packets(used), [SLOTS_CLOSED.to_vec()]);
            assert!(this.is_none() && desktop.window(SLOTS).is_none());
        });
    }

    #[test]
    fn cards_become_a_better_one() {
        // A card that is the best already, and one that becomes a better one.
        let cards = |tables: &Tables| {
            let mut cards: Vec<_> = tables.making.cards.iter().collect();
            cards.sort_by_key(|c| c.0);
            let of = |best: bool| *cards.iter().find(|c| (c.1.next == 0) == best).unwrap().0;
            vec![
                (1, of(true)),
                (2, of(false)),
                (3, of(false)),
                (4, 16_003_600),
            ]
        };
        with(cards, |shelf, offer| {
            let first = shelf.bag.items[1].kind;
            let mut one = offer.clone();
            one.items.truncate(1);
            let used = Refine::open(&mut None, What::Cards, one, &mut Desktop::default(), shelf);
            assert_eq!(packets(used), [CARDS_CLOSED.to_vec()]);

            let (mut this, mut desktop) = (None, Desktop::default());
            Refine::open(&mut this, What::Cards, offer, &mut desktop, shelf);
            let refine = this.as_mut().unwrap();
            assert_eq!(refine.items, [first]);
            refine.choose(0, first, shelf);
            assert!(refine.ready());
            refine.choose(2, 16_003_600, shelf);
            let packet = refine.packet((1, 1, 100, 100), shelf.tables);
            assert_eq!(packet, make_card(first, 0, 16_003_600, (1, 1, 100, 100)));
            // Not enough gold.
            let used = Refine::answer(&mut this, (What::Cards, -1, 100), &mut desktop, shelf);
            assert!(used.iter().any(|u| matches!(u, Used::Say(_))));
            assert_eq!(packets(used), [CARDS_CLOSED.to_vec()]);
        });
    }

    #[test]
    fn a_long_text_breaks() {
        let data = std::path::Path::new("../../data");
        let mut wardrobe = crate::character::Wardrobe::open(data).unwrap();
        let renderer = crate::viewer::tests::renderer(&mut wardrobe);
        let painter = Painter::open(&renderer, data).unwrap();
        let letters = painter.font(Font::Small);
        let width = letters.width("a 2 b");
        let art = numbered(
            &painter,
            Font::Small,
            (10, 20),
            width,
            "a {NUM} bc",
            (2, GAIN),
        );
        let places = art.into_iter().map(|art| match art {
            Art::Text(_, place, text, color, _) => (place, text, color),
            _ => panic!("no text"),
        });
        let after = |text| 10 + letters.width(text);
        assert_eq!(
            places.collect::<Vec<_>>(),
            [
                ((10, 20), "a ".into(), BROWN),
                ((after("a "), 20), "2".into(), GAIN),
                ((after("a 2"), 20), " b".into(), BROWN),
                ((10, 20 + letters.line()), "c".into(), BROWN),
            ]
        );
    }
}
