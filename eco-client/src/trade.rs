//! Handing items over: to an NPC such as a trash can, or in a trade with a player.
//!
//! From eco.exe: opening `0x7fcee0`, the window `0x7fbec0` and `0x7fc720`, commands `0x7fc5f0`, agreeing `0x7fcfe0`, carrying out
//! `0x7fd170`, what may be agreed to `0x7fd670`, what cannot be offered `0x7fc2e0`, taking all back `0x7fb3e0`.
//!
//! Asking a player for a trade belongs to the windows for other players. What is offered is in the bag.

use crate::bag::{Bag, Change};
use crate::info::Texts;
use crate::look::{EVENT, Tables};
use crate::stock::{Deed, ITEMS, Purpose, Shelf, Stock, slot_item};
use crate::text::{BROWN, Text};
use crate::ui::{
    Art, CLOSE, Control, Desktop, Font, Input, Kind, LOCK, Painter, Sheet, Sprite, Window, caption,
    commas,
};
use eco_protocol::goods::{self, Goods};
use eco_protocol::item::{BODY, EXCHANGEABLE, Item, TRANSFORMED};

pub const TRADE: u16 = 0x276;
const AGREE: u16 = 0x277;
const EXCHANGE: u16 = 0x278;
const LEAVE: u16 = 0x279;
const GOLD: u16 = 0x280;
/// The bars and cells of both sides.
const SCROLL: [u16; 2] = [0x281, 0x282];
const CELL: [u16; 2] = [0x300, 0x320];

/// Cells of one side.
const COLUMNS: usize = 5;
const CELLS: usize = 20;

#[derive(Default)]
struct Offer {
    /// The own one and the other.
    names: [String; 2],
    npc: bool,
    /// What the server knows of the own side.
    sent: (Vec<(u32, u16)>, u64),
    gold: u64,
    his: Vec<Item>,
    his_gold: u64,
    /// What can be pressed now.
    agree: bool,
    exchange: bool,
    leave: bool,
    /// It has been agreed to, and nothing can be changed.
    agreed: bool,
}

#[derive(Default)]
pub struct Trade(Option<Offer>);

/// The name of the text that says why it cannot be given to a player.
fn refusal(item: &Item, tables: &Tables) -> Option<&'static str> {
    let row = tables.items.get(&item.kind);
    let Some(row) = row.filter(|r| r.column(EVENT) & 1 == 0) else {
        return Some("GAME_TRADE_CANT_EVENT_ITEM");
    };
    let looks_locked = |r: &crate::look::Item| r.column(EVENT) & 0x200 != 0;
    match () {
        _ if row.cash => Some("LOCAL_TRADE_CANT_CHARGE_ITEM"),
        _ if row.locked
            || row.column(EVENT) & 0x40 != 0
            || tables.items.get(&item.look).is_some_and(looks_locked) =>
        {
            Some("LOCAL_TRADE_CANT_LOCK_ITEM")
        }
        _ if row.class == 0x0C => Some("LOCAL_TRADE_CANT_DEM_CHIP"),
        _ => None,
    }
}

impl Trade {
    pub fn hear(
        &mut self,
        news: Goods,
        own: &str,
        desktop: &mut Desktop,
        texts: &Texts,
    ) -> Vec<Deed> {
        if let Goods::Trade { name, npc } = news {
            self.0 = Some(Offer {
                names: [own.to_owned(), name],
                npc,
                leave: true,
                ..Default::default()
            });
            desktop.close(TRADE);
            desktop.open(Window {
                id: TRADE,
                at: (100, 60),
                size: (431, 260),
                title: Some(texts.get("GAME_TRADE_TITLE").to_owned()),
                ..Default::default()
            });
            return vec![Deed::Bag(Change::NothingOffered)];
        }
        let Some(offer) = &mut self.0 else {
            return Vec::new();
        };
        match news {
            Goods::TradeState { agree, exchange } => {
                (offer.agree, offer.exchange, offer.leave) = (agree, exchange, true);
                offer.agreed = !agree;
            }
            Goods::TradeClear => (offer.his, offer.his_gold) = (Vec::new(), 0),
            Goods::TradeItem(item) if offer.his.len() < 100 => offer.his.push(*item),
            Goods::TradeGold(gold) => offer.his_gold = gold,
            Goods::TradeRefused(code) => {
                let line = match code {
                    -8 | -6..=-1 => texts.get(&format!("GAME_SMSG_TRADE_ERR{}", -code)),
                    _ => "",
                };
                let mut deeds = vec![Deed::Line(line.to_owned())];
                deeds.extend(offer.empty(desktop));
                return deeds;
            }
            Goods::TradeOver => {
                self.0 = None;
                desktop.close(TRADE);
                return vec![Deed::Bag(Change::NothingOffered)];
            }
            _ => {}
        }
        Vec::new()
    }

    pub fn open(&self) -> bool {
        self.0.is_some()
    }

    /// The player goes on without it. Nothing is offered any more.
    pub fn close(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        self.0.take()?;
        desktop.close(TRADE);
        Some(Deed::Send(goods::LEAVE_TRADE.to_vec()))
    }

    /// An item on the side of the other one.
    pub fn item(&self, control: u16, id: u32) -> Option<&Item> {
        control.checked_sub(CELL[1])?;
        self.0.as_ref()?.his.get(id as usize)
    }

    pub fn prepare(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, painter: &Painter) {
        let (Some(offer), Some(window)) = (&mut self.0, desktop.window(TRADE)) else {
            return;
        };
        let part = |u, v, w, h| Sprite(Sheet::Frames, [u, v, w, h]);
        let gold = Sprite(Sheet::Labels, [192, 96, 48, 12]);
        let mut art = vec![
            Art::Stretch(part(32, 84, 16, 16), [215, 16, 231, 226]),
            Art::Stretch(part(16, 84, 16, 16), [0, 226, 429, 242]),
            Art::Sprite(gold, (53, 205)),
            Art::Sprite(gold, (268, 205)),
            Art::Dark([298, 202, 423, 218]),
        ];
        let small = &painter.small;
        for (name, left) in offer.names.iter().zip([9, 224]) {
            let name = small.shorten(name, 197);
            let x = left + (197 - small.width(&name)) / 2;
            art.push(Art::Text(Font::Small, (x, 26), name, BROWN, false));
        }
        let his = commas(offer.his_gold);
        let x = 421 - small.width(&his);
        art.push(Art::Text(Font::Small, (x, 204), his, u32::MAX, true));

        let mut controls = Vec::new();
        let counts = [shelf.bag.offered.len(), offer.his.len()];
        for (side, all) in counts.into_iter().enumerate() {
            let rows = all.div_ceil(COLUMNS);
            let view = CELLS / COLUMNS;
            let first = window.scrolled(SCROLL[side]).min(rows.saturating_sub(view));
            let left = 9 + 215 * side as i32;
            for n in 0..CELLS {
                let at = first * COLUMNS + n;
                let mut slot = match side {
                    0 => shelf.bag.offered.get(at).and_then(|&(id, n)| {
                        let mut slot = shelf.slot(shelf.bag.get(id)?, true);
                        (slot.count, slot.button) = (n, !offer.agreed);
                        Some(slot)
                    }),
                    _ => offer.his.get(at).map(|item| {
                        let mut slot = shelf.slot(item, true);
                        slot.item = Some(at as u32);
                        slot
                    }),
                }
                .unwrap_or_default();
                slot.frame = Some(part(176 + 36 * side as i32, 0, 36, 36));
                let x = left + 36 * (n % COLUMNS) as i32;
                let y = 50 + 36 * (n / COLUMNS) as i32;
                controls.push(Control {
                    id: CELL[side] + n as u16,
                    rect: [x, y, x + 36, y + 36],
                    kind: Kind::Slot(slot),
                });
            }
            controls.push(Control {
                id: SCROLL[side],
                rect: [left + 182, 51, left + 198, 193],
                kind: Kind::Scroll { rows, view, first },
            });
        }
        // An NPC takes no gold, and nothing changes once it is agreed to.
        let typed = match window.control(GOLD).map(|c| &mut c.kind) {
            Some(Kind::Input(input)) => std::mem::take(input),
            _ => {
                let mut input = Input::plain(12, &painter.text);
                input.digits = true;
                input.set(&offer.gold.to_string());
                input
            }
        };
        offer.gold = typed.text().parse().unwrap_or(0);
        if offer.npc || offer.agreed {
            let text = offer.gold.to_string();
            let x = 206 - small.width(&text);
            art.push(Art::Dark([83, 202, 208, 218]));
            art.push(Art::Text(Font::Small, (x, 204), text, u32::MAX, true));
        } else {
            controls.push(Control {
                id: GOLD,
                rect: [83, 202, 208, 218],
                kind: Kind::Input(typed),
            });
        }
        let button = |id, x, u, v| Control::button(id, [x, 235, 56, 16], Sheet::Buttons, (u, v));
        controls.push(button(AGREE, 106, 0, 0).when(offer.agree));
        controls.push(button(EXCHANGE, 187, 168, 160).when(offer.exchange));
        controls.push(button(LEAVE, 268, 56, 0).when(offer.leave));
        let width = window.size.0;
        controls.push(caption(CLOSE, width, 0, false));
        controls.push(caption(LOCK, width, 1, false));
        let focus = window.focused_id();
        window.controls = controls;
        window.art = art;
        focus.into_iter().for_each(|id| window.focus_on(id));
    }

    /// Items that come from the bag.
    pub fn mouse(&mut self, desktop: &mut Desktop, shelf: &mut Shelf, text: &Text) -> Vec<Deed> {
        let Some(offer) = &self.0 else {
            return Vec::new();
        };
        let twice = desktop
            .twice
            .take_if(|(window, _)| matches!(*window, ITEMS | TRADE));
        let drop = desktop
            .dropped
            .take_if(|d| d.from == TRADE || d.to.is_some_and(|(window, _)| window == TRADE));
        let middle = desktop.window(TRADE).map_or(0, |w| w.at.0) + 215;
        let drop = drop.filter(|d| d.from == ITEMS && desktop.cursor.0 < middle);
        let new = drop.map(|d| d.item);
        let new = new.or(twice.filter(|t| t.0 == ITEMS).map(|t| t.1));
        let Some(item) = new.and_then(|id| shelf.bag.get(id)) else {
            return Vec::new();
        };
        let locked = shelf.bag.locks(item, TRANSFORMED | EXCHANGEABLE);
        if offer.agreed || item.place != BODY || locked {
            return Vec::new();
        }
        let left = item.count.saturating_sub(shelf.bag.offered(item.id));
        if left < 2 {
            return vec![Deed::Many(Purpose::HandOver, item.id, left)];
        }
        let many = (item.id, item.kind, left, Purpose::HandOver);
        let (tables, texts) = (shelf.tables, shelf.texts);
        shelf.stock.ask_how_many(many, desktop, tables, texts, text);
        Vec::new()
    }

    /// So many more on the own side, or back. Otherwise the name of the text that says why it cannot be.
    pub fn put(
        &self,
        purpose: Purpose,
        id: u32,
        n: u16,
        bag: &Bag,
        tables: &Tables,
    ) -> Option<Result<Change, &'static str>> {
        let offer = self.0.as_ref().filter(|o| !o.agreed && n > 0)?;
        if purpose == Purpose::TakeBack {
            return Some(Ok(Change::TakeBack(id, n)));
        }
        let why = refusal(bag.get(id)?, tables).filter(|_| !offer.npc);
        Some(why.map_or(Ok(Change::Offer(id, n)), Err))
    }

    pub fn command(
        &mut self,
        control: u16,
        desktop: &mut Desktop,
        bag: &Bag,
        stock: &mut Stock,
        (tables, texts): (&Tables, &Texts),
        text: &Text,
    ) -> Vec<Deed> {
        let Some(offer) = &mut self.0 else {
            return Vec::new();
        };
        let gold = offer.gold;
        match control {
            AGREE => {
                if gold > bag.gold || bag.offered.iter().any(|r| r.1 > 999) {
                    let line = texts.get("GAME_SMSG_TRANSPORT_ERR3");
                    return vec![Deed::Line(line.to_owned())];
                }
                let mut deeds = Vec::new();
                let now = (bag.offered.clone(), gold);
                if now != offer.sent {
                    let rows: Vec<_> = now.0.iter().map(|&(id, n)| (id, n.into())).collect();
                    deeds.push(Deed::Send(goods::offer(&rows, gold)));
                    offer.sent = now;
                }
                deeds.push(Deed::Send(goods::agree(true)));
                offer.agree = false;
                deeds
            }
            EXCHANGE => {
                offer.exchange = false;
                vec![Deed::Send(goods::EXCHANGE.to_vec())]
            }
            LEAVE if offer.agreed => {
                offer.leave = false;
                vec![Deed::Send(goods::agree(false))]
            }
            LEAVE if !bag.offered.is_empty() => offer.empty(desktop).into(),
            // The window goes when the server says so.
            LEAVE => {
                offer.leave = false;
                vec![Deed::Send(goods::LEAVE_TRADE.to_vec())]
            }
            CLOSE => {
                let nothing = Deed::Bag(Change::NothingOffered);
                self.close(desktop).into_iter().chain([nothing]).collect()
            }
            _ if (CELL[0]..CELL[1]).contains(&control) && !offer.agreed => {
                let id = slot_item(desktop, TRADE, control);
                let Some(item) = id.and_then(|id| bag.get(id)) else {
                    return Vec::new();
                };
                let (id, n) = (item.id, bag.offered(item.id));
                if n < 2 {
                    return vec![Deed::Many(Purpose::TakeBack, id, n)];
                }
                let many = (id, item.kind, n, Purpose::TakeBack);
                stock.ask_how_many(many, desktop, tables, texts, text);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

impl Offer {
    /// Takes everything back.
    fn empty(&mut self, desktop: &mut Desktop) -> [Deed; 2] {
        (self.sent, self.gold) = Default::default();
        // Without its field the gold is written anew.
        if let Some(window) = desktop.window(TRADE) {
            window.controls.retain(|c| c.id != GOLD);
        }
        let packet = goods::offer(&[], 0);
        [Deed::Bag(Change::NothingOffered), Deed::Send(packet)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_protocol::item::IDENTIFIED;
    use std::path::Path;

    #[test]
    fn items_and_gold_are_offered_and_taken_back() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let text = Text::open(14).unwrap();
        let (mut desktop, mut bag, mut trade, mut stock) = (
            Desktop::default(),
            Bag::default(),
            Trade::default(),
            Stock::default(),
        );
        let event = tables.items.iter().find(|(_, r)| r.column(EVENT) & 1 != 0);
        let item = |id, kind, count| Item {
            id,
            kind,
            count,
            place: BODY,
            flags: IDENTIFIED,
            ..Default::default()
        };
        bag.items = vec![
            item(9, 10_000_101, 1),
            item(7, 10_000_101, 3),
            item(8, *event.unwrap().0, 1),
        ];
        let can = |npc| Goods::Trade {
            name: "B".into(),
            npc,
        };
        let state = |agree, exchange| Goods::TradeState { agree, exchange };
        let hear = |trade: &mut Trade, bag: &mut Bag, desktop: &mut Desktop, news| {
            for deed in trade.hear(news, "A", desktop, &texts) {
                let Deed::Bag(change) = deed else {
                    panic!("only the bag");
                };
                bag.apply(change, &tables);
            }
        };
        let mut press = |trade: &mut Trade, bag: &mut Bag, desktop: &mut Desktop, control| {
            let given = (&tables, &texts);
            let deeds = trade.command(control, desktop, bag, &mut stock, given, &text);
            let packets = deeds.into_iter().filter_map(|d| match d {
                Deed::Send(packet) => Some(packet),
                Deed::Line(line) => Some(line.into_bytes()),
                Deed::Bag(change) => {
                    bag.apply(change, &tables);
                    None
                }
                _ => panic!("not a packet"),
            });
            packets.collect::<Vec<_>>()
        };

        let put = |trade: &Trade, purpose, (id, n), bag: &mut Bag| {
            let put = trade.put(purpose, id, n, bag, &tables).transpose();
            put.map(|change| change.map_or((), |c| bag.apply(c, &tables)))
        };

        hear(&mut trade, &mut bag, &mut desktop, can(false));
        hear(&mut trade, &mut bag, &mut desktop, state(true, false));
        // More of the same is added, up to what there is.
        for (id, n) in [(9, 1), (7, 2), (7, 2)] {
            assert!(put(&trade, Purpose::HandOver, (id, n), &mut bag).is_ok());
        }
        let why = put(&trade, Purpose::HandOver, (8, 1), &mut bag);
        assert_eq!(why, Err("GAME_TRADE_CANT_EVENT_ITEM"));
        assert_eq!(bag.offered, [(7, 3), (9, 1)]);
        put(&trade, Purpose::TakeBack, (7, 1), &mut bag).unwrap();
        // First what is offered, then that it is right. What has not changed is not sent again.
        let sent = press(&mut trade, &mut bag, &mut desktop, AGREE);
        assert_eq!(
            sent,
            [goods::offer(&[(7, 2), (9, 1)], 0), goods::agree(true)]
        );
        let sent = press(&mut trade, &mut bag, &mut desktop, AGREE);
        assert_eq!(sent, [goods::agree(true)]);
        // Nothing changes now, and leaving takes three steps.
        hear(&mut trade, &mut bag, &mut desktop, state(false, true));
        put(&trade, Purpose::TakeBack, (7, 1), &mut bag).unwrap();
        assert_eq!(bag.offered(7), 2);
        let sent = press(&mut trade, &mut bag, &mut desktop, LEAVE);
        assert_eq!(sent, [goods::agree(false)]);
        hear(&mut trade, &mut bag, &mut desktop, state(true, false));
        let sent = press(&mut trade, &mut bag, &mut desktop, LEAVE);
        assert_eq!(sent, [goods::offer(&[], 0)]);
        assert!(bag.offered.is_empty());
        let sent = press(&mut trade, &mut bag, &mut desktop, LEAVE);
        assert_eq!(sent, [goods::LEAVE_TRADE.to_vec()]);
        hear(&mut trade, &mut bag, &mut desktop, Goods::TradeOver);
        assert!(!trade.open() && desktop.window(TRADE).is_none());

        // A trash can takes everything, and the cross closes at once.
        hear(&mut trade, &mut bag, &mut desktop, can(true));
        assert!(put(&trade, Purpose::HandOver, (8, 1), &mut bag).is_ok());
        assert_eq!(bag.offered, [(8, 1)]);
        let sent = press(&mut trade, &mut bag, &mut desktop, CLOSE);
        assert_eq!(sent, [goods::LEAVE_TRADE.to_vec()]);
        assert!(!trade.open() && bag.offered.is_empty());
    }
}
