//! Who is an enemy, and the colour of a name.
//!
//! From eco.exe: friend and foe `0x8e5020`, colours `0x8e4770`.

use eco_protocol::war::Camp;

/// Whoever is under the mouse.
pub const POINTED: u32 = 0xFFFF_EE60;
const WHITE: u32 = 0xFFFF_FFFF;
const PARTY: u32 = 0xFFFF_C480;
const FIGHTS: u32 = 0xFFFF_5B5D;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    Friend,
    Enemy,
    /// Not for skills of either.
    Neither,
}

/// How another player, or a pet with a camp of its own, stands to the player. `out`: dead, or plays dead.
/// TODO: without champions (mode 4), whom no map lets fight; add them with such maps.
pub fn stands(mine: &Camp, theirs: &Camp, party: bool, out: bool) -> Stands {
    let foe = |apart: bool| match (apart, out) {
        (false, _) => Stands::Friend,
        (true, false) => Stands::Enemy,
        (true, true) => Stands::Neither,
    };
    let apart = |mine: u8, theirs: u8| theirs & 15 != 0 && mine & theirs & 15 == 0;
    match (mine.modes[1], theirs.modes[1]) {
        (0, 0) if mine.side & 15 == 0 || !apart(mine.side, theirs.side) => Stands::Friend,
        (0, _) => Stands::Neither,
        (1, theirs) => foe(theirs == 1 && !party),
        (2, _) => foe(apart(mine.side, theirs.side)),
        (3, 3) => foe(apart(mine.group, theirs.group)),
        _ => Stands::Friend,
    }
}

/// Of a player or a pet: whoever fights is red, friend or foe.
pub fn color(camp: &Camp, party: bool) -> u32 {
    match camp.modes[1] {
        _ if party => PARTY,
        1..=3 => FIGHTS,
        _ => WHITE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friend_and_foe() {
        let camp = |mode, side| Camp {
            modes: [0x42, mode],
            side,
            group: 0,
        };
        let (free, arena) = (camp(0, 0), camp(1, 0));
        assert_eq!(stands(&free, &free, false, false), Stands::Friend);
        assert_eq!(stands(&free, &arena, false, false), Stands::Neither);
        assert_eq!(stands(&arena, &arena, false, false), Stands::Enemy);
        assert_eq!(stands(&arena, &arena, false, true), Stands::Neither);
        assert_eq!(stands(&arena, &arena, true, false), Stands::Friend);
        assert_eq!(stands(&arena, &free, false, false), Stands::Friend);
        let (east, west) = (camp(2, 1), camp(2, 2));
        assert_eq!(stands(&east, &west, true, false), Stands::Enemy);
        assert_eq!(stands(&east, &east, false, false), Stands::Friend);
        assert_eq!((color(&arena, false), color(&arena, true)), (FIGHTS, PARTY));
        assert_eq!(color(&free, false), WHITE);
    }
}
