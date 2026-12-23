//! Someone on something: the mount has no actor of its own on the wire, it comes with the outfit of its rider.
//!
//! From eco.exe: getting on `0x8e8610` and `0x8da870`, getting off `0x8e8060`, the seat `0x9014c0`,
//! seats for those that possess the rider `0x8fe610`, `0x86c2b0` and `0x903ba0`, or a machine body `0x8fe5a0`.

use super::{Actor, Body, Kind};
use crate::actor::Loader;
use crate::look::Tables;
use crate::walk::Gait;
use glam::{Mat4, Quat, Vec3};

/// By place: where a mount has a seat for whoever sits in its rider.
const SEATS: [&[u8]; 4] = [b"s_chara1", b"s_chara2", b"s_chara3", b"s_chara4"];

/// The seat of one who possesses the rider or the machine body.
#[derive(Clone, Copy)]
pub struct Perch {
    pub seat: Mat4,
    /// The host's, with whom it moves.
    pub gait: Option<Gait>,
    /// Row of the motions there, 0 for the own one.
    set: u32,
}

impl Perch {
    /// On a piece of furniture.
    pub fn at(seat: Mat4, set: u32) -> Self {
        Self {
            seat,
            gait: None,
            set,
        }
    }
}

impl Actor {
    /// Rides what its outfit says from now on. Gives whether it got off.
    pub fn ride(&mut self, tables: &Tables, loader: &mut Loader) -> bool {
        let ridden = match &self.body {
            Some(Body::Person(look, outfit)) => tables.ridden(look, outfit),
            _ => None,
        };
        let Some(ridden) = ridden else {
            return self.mount.take().is_some();
        };
        let body = Body::Creature(ridden.pict);
        if self
            .mount
            .as_ref()
            .is_some_and(|m| m.body == Some(body.clone()))
        {
            return false;
        }
        let mut mount = Actor::new(Kind::Pet);
        (mount.scale, mount.hides_rider) = (ridden.scale, ridden.hides);
        // It joins in with what its rider does.
        mount.special = self.special.map(|mut special| {
            if special.code != 0 {
                special.motion = tables.act(mount.set, special.code);
            }
            special
        });
        mount.first = self.first;
        mount.dress(body, tables, loader);
        self.mount = Some(Box::new(mount));
        false
    }

    /// The mount, if there is one, and then the actor itself: all that is drawn at its place.
    pub fn both(&self) -> impl Iterator<Item = &Actor> {
        let mount = self.mount.as_deref().filter(|_| !self.unseen);
        mount.into_iter().chain([self])
    }

    /// The seat for whoever is in this place of it, if what it rides has one, or its own machine body (`0x8fcf80`): of those
    /// only the ones that come whole, as set parts, have that bone.
    pub fn perch(
        &self,
        place: u8,
        (at, turned): (Vec3, Quat),
        gait: Option<Gait>,
        tables: &Tables,
    ) -> Option<Perch> {
        let place = usize::from(place);
        let (machine, item) = match &self.body {
            Some(Body::Person(look, outfit)) => {
                ((look.race, look.form) == (3, 1), outfit.mount.item)
            }
            _ => (false, 0),
        };
        let own = Some(self).filter(|_| machine && !self.unseen);
        let host = self.mount.as_deref().or(own)?;
        let seat = host.bone(at, turned, SEATS.get(place)?)?;
        // Lumeris names no item for a machine body: the guest keeps the motions of its own.
        let set = tables.items.get(&item).map_or(0, |i| i.seat_sets[place]);
        Some(Perch { seat, gait, set })
    }

    /// Where it is, or the seat of the furniture it is on.
    pub fn feet(&self, usual: Vec3) -> Vec3 {
        let perch = self.perch.filter(|_| self.seat.is_none());
        perch.map_or(usual, |perch| perch.seat.w_axis.truncate())
    }

    /// Does only what its own set of motions says.
    pub fn relax(&mut self) {
        self.special = None;
    }

    /// Sits there from now on, or nowhere.
    pub fn sit_on(&mut self, perch: Option<Perch>, tables: &Tables, loader: &mut Loader) {
        if perch.is_none() && self.perch.is_none() {
            return;
        }
        self.perch = perch;
        let Some(Body::Person(look, outfit)) = &self.body else {
            return;
        };
        let there = perch.map(|perch| perch.set).filter(|set| *set > 0);
        let set = there.unwrap_or_else(|| tables.set(look, outfit));
        if set != self.set {
            self.set = set;
            let body = Body::Person(look.clone(), outfit.clone());
            self.dress(body, tables, loader);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::Wardrobe;
    use eco_protocol::login::Character;
    use eco_protocol::map::Outfit;

    #[test]
    fn only_a_whole_machine_has_a_seat() {
        let mut wardrobe = Wardrobe::open(std::path::Path::new("../../data")).unwrap();
        let seat = |wardrobe: &mut Wardrobe, form, set: u32, place| {
            let mut host = Actor::new(Kind::Player);
            let look = Character {
                race: 3,
                form,
                ..Default::default()
            };
            let picture = wardrobe.tables.items.get(&set).map_or(0, |i| i.pict);
            let outfit = Outfit {
                pictures: vec![picture],
                ..Default::default()
            };
            let figure = wardrobe.person(&look, &outfit, &["111"]).unwrap();
            host.figure = Some((figure, Vec::new()));
            host.body = Some(Body::Person(Box::new(look), outfit));
            let at = (Vec3::X, Quat::IDENTITY);
            let perch = host.perch(place, at, None, &wardrobe.tables)?;
            Some((perch.set, perch.seat.w_axis.y > 0.0))
        };
        assert_eq!(seat(&mut wardrobe, 1, 0, 0), None);
        assert_eq!(seat(&mut wardrobe, 0, 0, 0), None);
        for set in [81_800_000, 81_800_500, 81_801_000] {
            assert_eq!(seat(&mut wardrobe, 1, set, 0), Some((0, true)));
            assert_eq!(seat(&mut wardrobe, 1, set, 1), None);
        }
    }
}
