//! What a character is besides its job: the dual job, and the body, the parts and the chips of a DEM. And what the
//! buttons of the equipment window do (`0x6beae0`).

use super::{Action, Field};
use crate::chip_shop::{self, ChipShop};
use crate::dem_ui::{self, DemUi};
use crate::demic::{self, Demic};
use crate::doll;
use crate::dual_ui::{self, DualUi};
use crate::hud::SYSTEM;
use crate::look::Tables;
use crate::machine::{self, Machine};
use crate::stock::{self, Deed, Shelf};
use crate::text::Text;
use crate::ui::{Command, Desktop, Painter};
use eco_protocol::dem::Dem;
use eco_protocol::dual::Dual;
use eco_protocol::item::TRANSFORMED;

#[derive(Default)]
pub struct Gear {
    pub dual: DualUi,
    pub dem: DemUi,
    pub shop: ChipShop,
    pub demic: Demic,
    /// What a menu of categories asks for.
    later: Vec<Deed>,
}

/// The race.
const DEM: u32 = 3;

pub fn owns(window: u16) -> bool {
    dual_ui::WINDOWS.contains(&window)
        || matches!(
            window,
            dem_ui::PARTS | dem_ui::COST_LIMIT | chip_shop::WINDOW | demic::WINDOW | demic::ASK
        )
}

impl Gear {
    pub fn close(&mut self, desktop: &mut Desktop) -> Vec<Deed> {
        let mut deeds = self.dem.close(desktop);
        deeds.extend(self.shop.close(desktop));
        deeds.extend(self.demic.close(desktop));
        deeds.extend(self.dual.close(desktop));
        deeds
    }

    /// A category from the list of all of them.
    pub fn choose(&mut self, window: u16, row: u32, desktop: &mut Desktop) {
        match window {
            chip_shop::WINDOW => self.later.extend(self.shop.choose(row)),
            demic::WINDOW => self.demic.choose(row),
            _ => self.dem.choose(row, desktop),
        }
    }
}

impl Field {
    pub(super) fn hear_dual(&mut self, news: Dual, tables: &Tables) -> Vec<Action> {
        let (desktop, texts) = (&mut self.desktop, &self.texts);
        let deed = self.gear.dual.hear(news, &tables.dual, desktop, texts);
        self.manage(deed, tables)
    }

    pub(super) fn hear_dem(&mut self, news: Dem, tables: &Tables) -> Vec<Action> {
        let texts = &self.texts;
        let said = self.gear.dem.hear(&news, &mut self.desktop, texts);
        let line = match &news {
            // `0x846b70`. Where only the form comes instead, the new look says that it worked.
            Dem::Form(Some(-2)) => texts.get("GAME_DEMFORM_ERROR2").to_owned(),
            Dem::Form(Some(n)) if *n != 0 => texts.get("GAME_DEMFORM_ERROR1").to_owned(),
            Dem::CostLimitIs { result: 0, cl, .. } if self.look.race == DEM => {
                self.me.cost_limit = Some((*cl).max(0) as u32);
                String::new()
            }
            _ => String::new(),
        };
        let line = said.unwrap_or(line);
        if !line.is_empty() {
            self.hud.log(SYSTEM, "", &line);
        }
        let data = (tables, texts.as_ref());
        let mut deeds = (self.gear.demic).hear(&news, &self.bag, &mut self.desktop, data);
        deeds.extend(self.gear.shop.hear(news, &mut self.desktop, texts));
        self.manage(deeds, tables)
    }

    /// The two bodies of a DEM for its equipment window.
    pub(super) fn dress_machine(&mut self, tables: &Tables) {
        if self.look.race != DEM || self.desktop.window(stock::EQUIPMENT).is_none() {
            return;
        }
        let bodies = machine::bodies(&self.look, &self.bag, &self.wearer(), tables);
        match &mut self.doll.machine {
            Some(machine) => machine.bodies = bodies,
            None => self.doll.machine = Some(Machine::new(bodies)),
        }
    }

    pub(super) fn use_gear(&mut self, used: Command, tables: &Tables, text: &Text) -> Vec<Action> {
        if used.1 == dem_ui::LIST && owns(used.0) {
            let name = |c| self.texts.get(&format!("GAME_PARTSSWITCH_{c}")).to_owned();
            let names = match used.0 {
                chip_shop::WINDOW => self.gear.shop.names(),
                demic::WINDOW => Demic::names(&self.texts),
                _ => (0..6).map(|c| (name(c), c)).collect(),
            };
            self.choose_from(used.0, names, text);
            return Vec::new();
        }
        let (desktop, texts) = (&mut self.desktop, &self.texts);
        if dual_ui::WINDOWS.contains(&used.0) {
            let deed = self.gear.dual.command(used, desktop, texts, text);
            return self.manage(deed, tables);
        }
        if used.0 == chip_shop::WINDOW {
            let deeds = (self.gear.shop).command(used, &self.bag, desktop, (tables, texts));
            return self.manage(deeds, tables);
        }
        if matches!(used.0, demic::WINDOW | demic::ASK) {
            let deed = self.gear.demic.command(used, desktop, texts, text);
            return self.manage(deed, tables);
        }
        let (own, stock) = (&self.me, &mut self.stock);
        let shelf = (&self.bag, tables, texts.as_ref(), text);
        let deeds = self.gear.dem.command(used, own, desktop, stock, shelf);
        self.manage(deeds, tables)
    }

    pub(super) fn gear_mouse(&mut self, dt: f32, tables: &Tables, text: &Text) -> Vec<Deed> {
        self.gear.dual.mouse(&mut self.desktop, &self.texts);
        let how = (self.me.levels.level, self.keys.control);
        let data = (tables, &self.skills, self.texts.as_ref(), text);
        let (desktop, stock) = (&mut self.desktop, &mut self.stock);
        let left = self.gear.demic.mouse(dt, how, desktop, stock, data);
        let said = self.gear.dual.said.take().or(self.gear.demic.said.take());
        self.message = said.or(self.message.take());
        let wearer = self.wearer();
        if let Some(place) = &self.place {
            let body = || {
                let [_, machine] = machine::bodies(&self.look, &self.bag, &wearer, tables);
                machine
            };
            let loader = (tables, &mut self.loader);
            let (map, desktop) = (&place.land.map, &mut self.desktop);
            self.gear.dem.update(dt, body, map, desktop, loader);
        }
        let mut deeds = std::mem::take(&mut self.gear.later);
        deeds.extend(left);
        let data = (tables, self.texts.as_ref());
        deeds.extend(self.gear.shop.mouse(&self.bag, &mut self.desktop, data));
        deeds.extend(self.put_part_on(tables));
        deeds
    }

    /// Two clicks on a part put it on (`0x8c6c40`).
    fn put_part_on(&mut self, tables: &Tables) -> Option<Deed> {
        let twice = &mut self.desktop.twice;
        let (_, id) = twice.take_if(|(window, _)| *window == dem_ui::PARTS)?;
        let item = self.bag.get(id)?;
        let locked = self.bag.locks(item, TRANSFORMED);
        let (gender, state) = (self.look.gender, (false, locked));
        self.stock
            .put_on(item, 0, gender, state, tables, &self.texts)
    }

    pub(super) fn prepare_gear(&mut self, painter: &mut Painter, tables: &Tables) {
        let own = &self.me;
        self.gear.dual.prepare(
            (own.dual as u16, own.levels.jobs[5] as u8),
            &tables.dual,
            &mut self.desktop,
            (&self.skills, &mut self.icons),
            (&self.texts, &self.loader),
            painter,
        );
        let riders = self.riders();
        let wearer = self.wearer();
        let mut shelf = Shelf {
            bag: &self.bag,
            stock: &mut self.stock,
            tables,
            texts: &self.texts,
            loader: &self.loader,
            wearer,
        };
        let large = self.doll.is_large();
        if self.doll.machine.is_some()
            && let Some(window) = self.desktop.window(stock::EQUIPMENT)
        {
            machine::fill(window, large, riders, &mut shelf);
        }
        let own = (&self.me, &self.values);
        let desktop = &mut self.desktop;
        self.gear
            .dem
            .prepare(own, self.bag.most, desktop, &mut shelf, painter);
        let (ui, loader) = (&mut self.company.ui, &self.loader);
        let chip = |kind| ui.emblem(tables.more.chip_picture(kind)?, loader);
        let backs = &mut self.gear.dem.backs;
        self.gear
            .shop
            .prepare(desktop, backs, &mut shelf, &mut { chip }, painter);
        let data = (tables, self.texts.as_ref(), &self.skills, &self.loader);
        let stock = shelf.stock;
        let mut picture = |name| ui.emblem(name, loader);
        let own = &self.me;
        self.gear
            .demic
            .prepare(own, desktop, (backs, stock), &mut picture, data, painter);
    }

    /// Gives nothing if it was another control.
    pub(super) fn equipment_button(&mut self, control: u16, text: &Text) -> Option<Vec<Action>> {
        match control {
            doll::EMOTIONS => {
                let (ui, desktop) = (&mut self.company.ui, &mut self.desktop);
                ui.toggle_emotions(desktop, &self.texts);
            }
            doll::SIGN => {
                if self.stance(self.id).inside {
                    self.notice(self.texts.get("GAME_EQUIP_SIGN_ERROR0").to_owned());
                    return Some(Vec::new());
                }
                let has = self.has_sign();
                self.with_ui(text, |ui, around| ui.sign_menu(has, around));
            }
            // TODO: that window is not here, open it from here once it is.
            doll::LOOKS => self.not_here("Appearance Change"),
            _ => return None,
        }
        Some(Vec::new())
    }
}
