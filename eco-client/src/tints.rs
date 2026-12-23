//! Colours of somebody in a state, which take turns. From eco.exe: `0x8f8fb0`, `0x900f30`, `0x905ab0` and `0x8fd460`.

use crate::character::Character;
use eco_render::{Drawable, Renderer};
use std::cell::Cell;

/// Word, bit and colour, in the order in which they are added.
#[rustfmt::skip]
const COLORS: [(usize, u32, [f32; 3]); 15] = [
    (0, 0, [0.706, 0.0, 1.0]), (0, 2, [1.0, 0.882, 0.0]), (0, 7, [0.0, 0.823, 1.0]), (0, 1, [0.1, 0.0, 0.3]),
    (1, 0, [1.0, 0.188, 0.0]), (1, 6, [0.0, 0.282, 1.0]), (1, 16, [0.706, 0.0, 1.0]), (5, 1, [0.0, 1.0, 0.282]),
    (5, 22, [0.0, 0.0, 1.0]), (6, 3, [1.0, 0.288, 0.208]), (9, 3, [1.0, 0.0, 1.0]), (10, 5, [0.7, 0.7, 0.0]),
    (10, 6, [0.0, 0.4, 0.6]), (10, 7, [0.7, 0.7, 0.0]), (10, 8, [0.0, 0.4, 0.6]),
];

#[derive(Default)]
pub struct Tints {
    /// Of [`COLORS`].
    list: Vec<usize>,
    index: usize,
    time: f32,
    /// What the meshes have now.
    painted: Cell<Option<[f32; 3]>>,
}

impl Tints {
    pub fn become_so(&mut self, old: &[u32; 12], new: &[u32; 12]) {
        for (i, (word, bit, _)) in COLORS.iter().enumerate() {
            match [old, new].map(|words| words[*word] >> bit & 1 != 0) {
                [false, true] => self.list.push(i),
                [true, false] => {
                    self.list.retain(|&other| other != i);
                    self.index = 0;
                }
                _ => {}
            }
        }
    }

    pub fn update(&mut self, dt: f32) {
        self.time += dt;
        if self.time > 1.0 {
            self.time = 0.0;
            self.index = (self.index + 1) % self.list.len().max(1);
        }
    }

    fn color(&self) -> Option<[f32; 3]> {
        self.list.get(self.index).map(|&i| COLORS[i].2)
    }

    /// The meshes are new.
    pub fn fresh(&self) {
        self.painted.set(None);
    }

    /// The colour takes the place of the one that the meshes have where no light falls.
    pub fn paint(&self, renderer: &Renderer, character: &Character, drawables: &[Drawable]) {
        let color = self.color();
        if self.painted.replace(color) == color {
            return;
        }
        for (piece, drawable) in character.pieces().zip(drawables) {
            let mut material = piece.material.clone();
            if let Some([r, g, b]) = color {
                material.ambient = [r, g, b, material.ambient[3]];
            }
            renderer.repaint(drawable, &material, [0.0; 2]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_take_turns() {
        let mut tints = Tints::default();
        let (none, mut both) = ([0; 12], [0; 12]);
        both[0] = 3;
        tints.become_so(&none, &both);
        let red = |tints: &Tints| tints.color().map(|c| c[0]);
        assert_eq!(red(&tints), Some(0.706));
        tints.update(1.1);
        assert_eq!(red(&tints), Some(0.1));
        let mut one = none;
        one[0] = 2;
        tints.become_so(&both, &one);
        tints.update(1.1);
        assert_eq!(red(&tints), Some(0.1));
        tints.become_so(&one, &none);
        assert_eq!(red(&tints), None);
    }
}
