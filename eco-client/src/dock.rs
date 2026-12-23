//! The equipment window sticks to the side of the status window.
//!
//! From eco.exe: the test `0x6bc4e0`, following `0x7ebe90` and `0x7eda70`, opening and closing both `0x7e8f20` and `0x7ed570`.

use crate::places::{EQUIPMENT, STATUS};
use crate::ui::Desktop;

const NEAR: i32 = 10;

/// Place and size.
type Seen = Option<((i32, i32), (i32, i32))>;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Free,
    Left,
    Right,
}

#[derive(Default)]
pub struct Dock {
    /// Where the equipment window is, seen from the other.
    pub side: Side,
    /// Both windows in the last frame: equipment and status.
    seen: [Seen; 2],
}

fn side(equipment: Seen, status: Seen) -> Side {
    let (Some((e, (width, _))), Some((s, (wide, _)))) = (equipment, status) else {
        return Side::Free;
    };
    let near = |a: i32, b: i32| (a - b).abs() < NEAR;
    match () {
        _ if !near(e.1, s.1) => Side::Free,
        _ if near(e.0, s.0 + wide) => Side::Right,
        _ if near(e.0 + width, s.0) => Side::Left,
        _ => Side::Free,
    }
}

impl Dock {
    /// Once in a frame. The client asks when the mouse drags one of the windows; here it counts that a place is another one.
    pub fn update(&mut self, desktop: &mut Desktop) {
        let mut now = |id| desktop.window(id).map(|w| (w.at, w.size));
        let mut new = [now(EQUIPMENT), now(STATUS)];
        let [e, s] = new;
        let status_moved = s != self.seen[1];
        let free = self.side == Side::Free || self.seen[1].is_none();
        let tested = e != self.seen[0] || status_moved && free;
        if tested {
            self.side = side(e, s);
        }
        // A test that finds them near makes the other one snap as well.
        if let (true, Some((_, (width, high))), Some(((x, y), (wide, _)))) =
            ((status_moved || tested) && self.side != Side::Free, e, s)
        {
            let screen = desktop.size.0;
            // Too near to the edge it goes to the other side.
            self.side = match self.side {
                Side::Right if wide < screen && x + wide >= screen - NEAR => Side::Left,
                Side::Left if wide < screen && x <= NEAR => Side::Right,
                side => side,
            };
            let at = match self.side {
                Side::Left => x - width,
                _ => x + wide,
            };
            if let Some(window) = desktop.window(EQUIPMENT) {
                window.at = (at, y);
                new[0] = Some((window.at, (width, high)));
            }
        }
        self.seen = new;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Window;

    #[test]
    fn windows_stick_together() {
        let (mut desktop, mut dock) = (Desktop::default(), Dock::default());
        desktop.resize((1024, 768));
        for (id, at, width) in [(STATUS, (100, 50), 200), (EQUIPMENT, (305, 55), 148)] {
            let size = (width, 300);
            desktop.open(Window {
                id,
                at,
                size,
                ..Default::default()
            });
        }
        let mut put = |id, at| {
            desktop.window(id).unwrap().at = at;
            dock.update(&mut desktop);
            (dock.side, desktop.window(EQUIPMENT).unwrap().at)
        };
        assert_eq!(put(STATUS, (100, 50)), (Side::Right, (300, 50)));
        // It follows, and jumps to the other side at the edge of the screen.
        assert_eq!(put(STATUS, (200, 60)), (Side::Right, (400, 60)));
        assert_eq!(put(STATUS, (820, 60)), (Side::Left, (672, 60)));
        assert_eq!(put(STATUS, (5, 60)), (Side::Right, (205, 60)));
        // Let go of near the other one, it snaps to it.
        assert_eq!(put(EQUIPMENT, (209, 66)), (Side::Right, (205, 60)));
        // Pulled off, it stays where it is.
        assert_eq!(put(EQUIPMENT, (400, 60)).0, Side::Free);
        assert_eq!(put(STATUS, (100, 60)), (Side::Free, (400, 60)));
        assert_eq!(put(STATUS, (201, 60)).0, Side::Right);
    }
}
