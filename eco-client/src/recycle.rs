//! Items given back for points: the window that takes them, and the gauge of the whole world.
//!
//! From eco.exe: the delivery `0x7bc260`, `0x7bc5e0`, `0x7bd900` and `0x7be0f0`, what of the bag shows `0x7bd480`, moving
//! `0x7bd5e0`, its questions `0x7be7c0` and `0x7be890`; the gauge `0x7bc320`, `0x7bcc50`, `0x7bda30` and `0x7beb20`; the
//! answers `0x866060` to `0x866390`.
//! TODO: nothing of the effects that run once the gauge is full (`0x2260` to `0x2262`), add them when a server sends those.

use crate::bag::Bag;
use crate::info::Texts;
use crate::journey::frame;
use crate::look::Tables;
use crate::stall::{CHOSEN, grid_slot, lines, moved, right, scroll};
use crate::stock::{Deed, Purpose, Shelf, cross, name};
use crate::text::{BROWN, Text};
use crate::ui::{
    Art, At, CLOSE, Command, Control, Desktop, Font, Kind, OK, Painter, Sheet, Sprite, Window,
    question, text,
};
use eco_protocol::item::{EXCHANGEABLE, Item, TRAINED, TRANSFORMED};
use eco_protocol::recycle::{ASK_GAUGE, LEAVE, Recycle, deliver};

pub const GAUGE: u16 = 0x27D8;
pub const DELIVERY: u16 = 0x27F1;
const SURE: u16 = 0x27F7;
/// Windows of this port, the original has one box for all questions.
const TOO_MANY: u16 = 0x27F8;
const PARTNER: u16 = 0x27F9;
pub const WINDOWS: [u16; 5] = [GAUGE, DELIVERY, SURE, TOO_MANY, PARTNER];
const DELIVER: u16 = 0x27F6;
/// 0x15 in the original, which is another button here.
const HELP: u16 = 0x90;
const LEFT: u16 = 0x100;
const RIGHT: u16 = 0x140;
const SCROLL_LEFT: u16 = 0x180;
const SCROLL_RIGHT: u16 = 0x181;
const KINDS: usize = 100;
const FULL: u16 = 10_000;
const MOST_POINTS: i64 = 1_000_000_000;

#[derive(Default)]
struct Delivery {
    /// Own items and how many.
    goods: Vec<(u32, u16)>,
    /// Percent of the points that the player gets.
    rate: i16,
    /// A partner that is asked about.
    partner: u32,
}

#[derive(Default)]
pub struct Recycling {
    gauge: u16,
    points: i32,
    delivery: Option<Delivery>,
    /// The world is told how much was added to its gauge while that is not full.
    told: bool,
    fresh: bool,
    pub message: Option<String>,
}

/// TODO: an own partner that is about is refused only if the bag knows it is taken, add `0x570970` when the server takes one.
fn takes(item: &Item, bag: &Bag, tables: &Tables) -> bool {
    !bag.locks(item, EXCHANGEABLE | TRANSFORMED)
        && (tables.items.get(&item.kind)).is_some_and(|r| r.recycled.is_some())
}

impl Delivery {
    fn chosen(&self, id: u32) -> u16 {
        self.goods.iter().find(|r| r.0 == id).map_or(0, |r| r.1)
    }

    fn left<'a>(&self, bag: &'a Bag, tables: &Tables) -> Vec<(&'a Item, u16)> {
        let own = bag.shown().into_iter().filter(|i| takes(i, bag, tables));
        own.map(|i| (i, i.count.saturating_sub(self.chosen(i.id))))
            .filter(|r| r.1 > 0)
            .collect()
    }

    fn carry(&mut self, id: u32, into: bool, n: u16, bag: &Bag) {
        let row = self.goods.iter().position(|r| r.0 == id);
        if !into {
            if let Some(at) = row {
                self.goods[at].1 = self.goods[at].1.saturating_sub(n);
            }
        } else if self.goods.len() < KINDS {
            let have = bag.get(id).map_or(0, |i| i.count);
            let n = n.min(have.saturating_sub(self.chosen(id)));
            match row {
                Some(at) if self.goods[at].1 + n < 1000 => self.goods[at].1 += n,
                Some(_) => {}
                None => self.goods.push((id, n)),
            }
        }
        self.goods.retain(|r| r.1 > 0);
    }

    /// How many points more than there can be.
    fn excess(&self, own: i32, bag: &Bag, tables: &Tables) -> i64 {
        let points = self.goods.iter().filter_map(|&(id, n)| {
            let row = tables.items.get(&bag.get(id)?.kind)?;
            Some((f64::from(row.recycled?) * f64::from(self.rate) * 0.01 * f64::from(n)) as i64)
        });
        i64::from(own) + points.sum::<i64>().min(MOST_POINTS) - MOST_POINTS
    }
}

impl Recycling {
    pub fn hear(&mut self, news: Recycle, desktop: &mut Desktop, texts: &Texts) -> Vec<Deed> {
        let line = |key: &str| vec![Deed::Line(texts.get(key).to_owned())];
        match news {
            Recycle::Gauge { gauge, points } => {
                (self.gauge, self.points, self.fresh) = (gauge, points, true);
            }
            Recycle::Counter {
                gauge,
                points,
                rate,
            } => {
                let deeds = self.close(desktop);
                (self.gauge, self.points, self.fresh) = (gauge, points, true);
                self.told = gauge < FULL;
                self.delivery = Some(Delivery {
                    rate,
                    ..Default::default()
                });
                let title = texts.get("GAME_RECYCLEDELIVERYWND_TITTLE");
                desktop.open(Window {
                    plain: true,
                    ..frame(desktop, DELIVERY, (430, 363), title, None)
                });
                return deeds.into_iter().collect();
            }
            Recycle::Done {
                result: 0,
                gauge,
                points,
            } => {
                (self.gauge, self.points) = (gauge, points);
                if points > 999_999_999 {
                    let text = texts.get("GAME_RECYCLEDELIVERYWND_RESULT_POINT");
                    self.message = Some(text.to_owned());
                }
                return self.close(desktop).into_iter().collect();
            }
            Recycle::Done { result: -2, .. } => return line("GAME_RECYCLEDELIVERYWND_ERRMSG"),
            Recycle::Done { .. } => return line("GAME_ITEM_DELIVERY_ERRLOG"),
            Recycle::World(points) if self.told => {
                let text = texts.get("GAME_RECYCLEDELIVERY_WORLDPOINT_LOG");
                return vec![Deed::Line(text.replace("%lld", &points.to_string()))];
            }
            Recycle::World(_) => {}
        }
        Vec::new()
    }

    /// The row of the menus. The gauge opens with the answer.
    pub fn toggle(&mut self, desktop: &mut Desktop) -> Option<Vec<u8>> {
        match desktop.take(GAUGE) {
            Some(_) => None,
            None => Some(ASK_GAUGE.to_vec()),
        }
    }

    /// The server is told whatever closes the window (`0x7bd880`).
    pub fn close(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        self.delivery.take()?;
        for id in [DELIVERY, SURE, TOO_MANY, PARTNER] {
            desktop.close(id);
        }
        Some(Deed::Send(LEAVE.to_vec()))
    }

    pub fn mouse(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, letters: &Text) {
        let Some((_, id, whole)) = moved(desktop, &[DELIVERY]) else {
            return;
        };
        let (number, into) = (id & !CHOSEN, id & CHOSEN == 0);
        let (Some(delivery), Some(item)) = (&mut self.delivery, shelf.bag.get(number)) else {
            return;
        };
        if into && item.flags & TRAINED != 0 {
            let text = shelf.texts.get("GAME_PARTNER_DROP_CONFIRMMSGBOX0");
            let text = text.replace("%s", &name(item, shelf.tables, shelf.texts));
            let text = text.replace("$r", "\n");
            desktop.open(question(PARTNER, &text, letters, desktop.size));
            delivery.partner = number;
            return;
        }
        let chosen = delivery.chosen(number);
        let have = if into {
            item.count.saturating_sub(chosen)
        } else {
            chosen
        };
        if have > 1 && !whole {
            let many = (number, item.kind, have, Purpose::Shop(DELIVERY, into));
            let (tables, texts) = (shelf.tables, shelf.texts);
            (shelf.stock).ask_how_many(many, desktop, tables, texts, letters);
            return;
        }
        delivery.carry(number, into, have, shelf.bag);
    }

    pub fn carry(&mut self, id: u32, into: bool, n: u16, bag: &Bag) {
        if let Some(delivery) = &mut self.delivery {
            delivery.carry(id, into, n, bag);
        }
    }

    pub fn command(
        &mut self,
        (window, control): Command,
        desktop: &mut Desktop,
        bag: &Bag,
        (tables, texts, letters): (&Tables, &Texts, &Text),
    ) -> Option<Deed> {
        if window == GAUGE {
            // The original says "/recycle_help" here. A server that does not know it would say it aloud, so nothing is sent.
            if control == CLOSE {
                desktop.close(GAUGE);
            }
            return None;
        }
        let delivery = self.delivery.as_mut()?;
        let send = |d: &Delivery| Some(Deed::Send(deliver(&d.goods)));
        match window {
            DELIVERY if control == CLOSE && delivery.goods.is_empty() => {
                return self.close(desktop);
            }
            // Leaving with something chosen asks to deliver it.
            DELIVERY if matches!(control, CLOSE | DELIVER) => {
                let text = texts.get("GAME_RECYCLEDELIVERYWND_CONFIRM");
                desktop.open(question(SURE, text, letters, desktop.size));
            }
            DELIVERY => {}
            _ => {
                desktop.close(window);
                match window {
                    _ if control != OK => {}
                    PARTNER => {
                        let id = std::mem::take(&mut delivery.partner);
                        delivery.carry(id, true, u16::MAX, bag);
                    }
                    SURE => match delivery.excess(self.points, bag, tables) {
                        n @ 1.. => {
                            let text = texts.get("GAME_RECYCLEDELIVERYWND_CONFIRM_POINT");
                            let text = text.replace("%d", &n.to_string()).replace("$r", "\n");
                            desktop.open(question(TOO_MANY, &text, letters, desktop.size));
                        }
                        _ => return send(delivery),
                    },
                    _ => return send(delivery),
                }
            }
        }
        None
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, painter: &Painter) {
        self.prepare_gauge(desktop, shelf.texts, painter);
        let (Some(delivery), Some(window)) = (&mut self.delivery, desktop.window(DELIVERY)) else {
            return;
        };
        let bag = shelf.bag;
        delivery.goods.retain_mut(|r| {
            r.1 = r.1.min(bag.get(r.0).map_or(0, |i| i.count));
            r.1 > 0
        });
        let (w, h) = window.size;
        let part = |u| Sprite(Sheet::Frames, [u, 84, 16, 16]);
        let mut art = vec![
            Art::Sprite(Sprite(Sheet::Tabs, [0, 19, 40, 19]), (11, 24)),
            Art::Stretch(part(16), [1, 42, 216, 58]),
            Art::Stretch(part(16), [1, 311, 216, 327]),
        ];
        lines(&mut art, 215, h, false);
        let mut controls = vec![cross(w)];
        let left = delivery.left(bag, shelf.tables);
        let goods = delivery.goods.iter();
        let goods: Vec<_> = goods
            .filter_map(|&(id, n)| Some((bag.get(id)?, n)))
            .collect();
        for (list, first, bar, mark, (x, y), at) in [
            (left, LEFT, SCROLL_LEFT, 0, (9, 51), [191, 51, 207, 303]),
            (
                goods,
                RIGHT,
                SCROLL_RIGHT,
                CHOSEN,
                (224, 24),
                [405, 24, 421, 348],
            ),
        ] {
            let view = (at[3] - at[1]) as usize / 36;
            let rows = list.len() / 5 + 1;
            let top = window.scrolled(bar).min(rows.saturating_sub(view));
            for n in 0..view * 5 {
                let slot = list.get(top * 5 + n).map(|&(item, count)| {
                    let mut slot = shelf.slot(item, true);
                    (slot.item, slot.count) = (Some(mark | item.id), count);
                    slot
                });
                let at = (x + 36 * (n % 5) as i32, y + 36 * (n / 5) as i32);
                controls.push(grid_slot(first + n as u16, at, slot.unwrap_or_default()));
            }
            controls.push(scroll(bar, at, rows, view, top));
        }
        let word = |key: &str| (shelf.texts).get(&format!("GAME_RECYCLEDELIVERYWND_{key}"));
        let count = delivery.goods.len();
        let line = word("ITEMNUM").replacen("%d", &count.to_string(), 1);
        let line = line.replacen("%d", &KINDS.to_string(), 1);
        let tag = word("ITEMNUM_TAG").to_owned();
        art.push(Art::Text(Font::Small, (2, 316), tag, BROWN, false));
        right(painter, &mut art, line, (208, 316), BROWN);
        let button = Control::button(DELIVER, [73, 339, 56, 16], Sheet::Buttons, (0, 0));
        controls.push(button.when(count > 0));
        window.art = art;
        window.refill(controls);
    }

    fn prepare_gauge(&mut self, desktop: &mut Desktop, texts: &Texts, painter: &Painter) {
        const SIZE: (i32, i32) = (320, 110);
        let word = |key: &str| texts.get(&format!("GAME_RECYCLEWND_{key}"));
        if std::mem::take(&mut self.fresh) && desktop.window(GAUGE).is_none() {
            desktop.open(Window {
                at: (5, 161),
                ..frame(desktop, GAUGE, SIZE, word("TITTLE"), None)
            });
        }
        let Some(window) = desktop.window(GAUGE) else {
            return;
        };
        let (w, h) = SIZE;
        let part = |rect, at| Art::Sprite(Sprite(Sheet::Part28, rect), at);
        let line = |rect, font, word: &str, at| text(painter, rect, font, word, BROWN, at);
        let mut art = vec![
            line([5, 16, 98, 14], Font::Usual, word("GAUGE_TAG"), At::Left),
            Art::Sprite(Sprite(Sheet::Part26, [130, 110, 20, 20]), (8, 39)),
        ];
        // All of the picture, however short it gets.
        let full = Sprite(Sheet::Part28, [0, 0, 256, 17]);
        art.push(Art::Stretch(full, [38, 41, 38 + width(self.gauge), 58]));
        art.push(part([126, 34, 130, 20], (36, 39)));
        art.push(part([127, 54, 129, 20], (166, 39)));
        let mut rest = i32::from(self.gauge / 100);
        for x in [266, 258, 250] {
            let u = match rest % 10 {
                0 => 87,
                digit => 7 + 8 * digit,
            };
            art.push(part([u, 35, 8, 16], (x, 41)));
            rest /= 10;
            if rest == 0 {
                break;
            }
        }
        art.push(part([95, 35, 8, 16], (278, 41)));
        let points = word("POINT").replace("%d", &self.points.to_string());
        let at = [5, h - 25, 126, 14];
        art.push(line(at, Font::Usual, word("POINT_TAG"), At::Left));
        right(painter, &mut art, points, (295, h - 24), BROWN);
        let tip = |text: &str| Kind::Tip(text.to_owned());
        let help = [w - 53, -13, w - 29, 11];
        window.art = art;
        window.refill(vec![
            cross(w),
            // Which of the four pictures is the pressed one is taken from the close button.
            Control::button(HELP, [w - 53, -13, 24, 24], Sheet::Screenshot, (232, 19))
                .looks([0, 1, 0, 3, 0]),
            Control {
                id: 0,
                rect: help,
                kind: tip(word("HELPTOOL")),
            },
            Control {
                id: 0,
                rect: [w - 36, 1, w - 22, 15],
                kind: tip(word("HELP")),
            },
        ]);
    }
}

/// Of the bar.
fn width(gauge: u16) -> i32 {
    ((f32::from(gauge) * 0.0001 * 256.0) as i32).min(256)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_protocol::item::BODY;

    #[test]
    fn the_gauge() {
        assert_eq!(
            [0, 40, 4050, 10_000, 60_000].map(width),
            [0, 1, 103, 256, 256]
        );
    }

    #[test]
    fn what_is_delivered() {
        let data = std::path::Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let letters = Text::open(crate::text::LINE).unwrap();
        let worth = |n: fn(i32) -> bool| {
            let mut kinds = tables.items.iter();
            let found = kinds.find(|(_, r)| r.recycled.is_some_and(n));
            *found.unwrap().0
        };
        let kinds = [worth(|n| n > 0), worth(|n| n == 0), 10_000_000];
        let items = kinds.into_iter().zip(5..).map(|(kind, id)| Item {
            id,
            kind,
            count: 1000,
            place: BODY,
            ..Default::default()
        });
        let mut bag = Bag::default();
        bag.items = items.collect();
        let (mut desktop, mut world) = (Desktop::default(), Recycling::default());
        let counter = Recycle::Counter {
            gauge: 40,
            points: 999_999_999,
            rate: 100,
        };
        assert!(world.hear(counter, &mut desktop, &texts).is_empty());
        let left = world.delivery.as_ref().unwrap().left(&bag, &tables);
        assert_eq!(left.iter().map(|r| r.0.id).collect::<Vec<_>>(), [5, 6]);

        world.carry(5, true, 600, &bag);
        world.carry(5, true, 400, &bag);
        assert_eq!(world.delivery.as_ref().unwrap().goods, [(5, 600)]);
        world.carry(5, true, 399, &bag);
        world.carry(6, true, 3, &bag);
        world.carry(6, false, 1, &bag);
        assert_eq!(world.delivery.as_ref().unwrap().goods, [(5, 999), (6, 2)]);

        // Closing asks whether to deliver, and then about the points that are lost.
        let given = (&tables, &texts, &letters);
        let press = |command, desktop: &mut Desktop, world: &mut Recycling| match world
            .command(command, desktop, &bag, given)
        {
            Some(Deed::Send(packet)) => packet,
            _ => Vec::new(),
        };
        assert!(press((DELIVERY, CLOSE), &mut desktop, &mut world).is_empty());
        assert!(press((SURE, OK), &mut desktop, &mut world).is_empty());
        let packet = press((TOO_MANY, OK), &mut desktop, &mut world);
        assert_eq!(packet, deliver(&[(5, 999), (6, 2)]));
        let failed = Recycle::Done {
            result: -2,
            gauge: 0,
            points: 0,
        };
        assert_eq!(world.hear(failed, &mut desktop, &texts).len(), 1);
        assert!(desktop.window(DELIVERY).is_some());
        let done = Recycle::Done {
            result: 0,
            gauge: 0,
            points: 0,
        };
        let left = world.hear(done, &mut desktop, &texts);
        assert!(matches!(&left[..], [Deed::Send(p)] if *p == LEAVE));
        assert!(desktop.window(DELIVERY).is_none());
    }
}
