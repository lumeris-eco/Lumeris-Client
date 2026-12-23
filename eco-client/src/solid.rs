//! Boxes that nobody walks through, as on a flying garden.
//!
//! From eco.exe: a step among them `0x53b2a0`, sliding along `0x53c6b0`, the nearest point of a box `0x96d4d0`.

use eco_assets::mrb::HitBox;
use glam::{Mat4, Quat, Vec2, Vec3};
use std::f32::consts::FRAC_PI_2;

/// Of the ball that a character is here.
const RADIUS: f32 = 35.0;
/// Whoever is this far below it goes under it.
const HEADROOM: f32 = 160.0;

/// A box in the map.
#[derive(Clone)]
pub struct Solid {
    center: Vec3,
    half: Vec3,
    axes: [Vec3; 3],
}

impl Solid {
    pub fn new(b: &HitBox, root: Mat4) -> Self {
        let axes = b.axes.map(|axis| root.transform_vector3(axis.into()));
        Self {
            center: root.transform_point3(b.center.into()),
            half: Vec3::from(b.size) / 2.0 * Vec3::from(axes.map(Vec3::length)),
            axes: axes.map(Vec3::normalize_or_zero),
        }
    }

    /// How far it reaches up and down from its middle (`0x96d790`).
    fn reach(&self) -> f32 {
        (0..3).map(|i| (self.axes[i].y * self.half[i]).abs()).sum()
    }

    pub fn top(&self) -> f32 {
        self.center.y + self.reach()
    }

    pub fn bottom(&self) -> f32 {
        self.center.y - self.reach()
    }

    pub fn raised(&self, by: f32) -> Self {
        let mut solid = self.clone();
        solid.center.y += by;
        solid
    }

    pub fn corners(&self) -> impl Iterator<Item = Vec3> {
        (0..8).map(|n| {
            let side = |i: usize| {
                if n >> i & 1 == 0 {
                    self.half[i]
                } else {
                    -self.half[i]
                }
            };
            self.center + (0..3).map(|i| self.axes[i] * side(i)).sum::<Vec3>()
        })
    }

    /// Whether two boxes go into each other: no plane between them.
    pub fn meets(&self, other: &Self) -> bool {
        let (a, b) = (self.axes, other.axes);
        let across = a.iter().flat_map(|a| b.map(|b| a.cross(b)));
        let off = other.center - self.center;
        let part = |s: &Self, way: Vec3| -> f32 {
            (0..3).map(|i| (s.axes[i].dot(way) * s.half[i]).abs()).sum()
        };
        let mut ways = a.into_iter().chain(b).chain(across);
        ways.all(|way| {
            way.length_squared() < 1e-6 || off.dot(way).abs() < part(self, way) + part(other, way)
        })
    }

    fn holds(&self, at: Vec3) -> bool {
        if self.bottom() > at.y + HEADROOM {
            return false;
        }
        let off = at - self.center;
        let near: Vec3 = (0..3)
            .map(|i| self.axes[i] * off.dot(self.axes[i]).clamp(-self.half[i], self.half[i]))
            .sum();
        near.distance_squared(off) <= RADIUS * RADIUS
    }

    /// The four directions that its sides face.
    fn sides(&self) -> [Vec3; 4] {
        let up = (0..3).max_by(|&i, &j| self.axes[i].y.abs().total_cmp(&self.axes[j].y.abs()));
        let side = self.axes[(up.unwrap_or(1) + 1) % 3];
        [0.0, 1.0, 2.0, 3.0]
            .map(|n| (Quat::from_rotation_y(n * FRAC_PI_2) * side).normalize_or_zero())
    }
}

/// From `old` by `step`, or along the side of the box that is in the way. In a corner it stays.
/// The client looks at each model by itself and then at all furniture again, which comes to the same.
pub fn slide(solids: &[Solid], old: Vec2, step: Vec2, height: f32) -> Vec2 {
    let up = |v: Vec2| Vec3::new(v.x, height, v.y);
    let step = up(step).with_y(0.0);
    let old = up(old);
    let hit = |at: Vec3| solids.iter().find(|solid| solid.holds(at));
    let Some(solid) = hit(old + step) else {
        return Vec2::new(old.x + step.x, old.z + step.z);
    };
    let ways = solid
        .sides()
        .into_iter()
        .filter(|side| side.dot(step) >= 0.0);
    let mut ends = ways.map(|side| old + side * side.dot(step));
    let end = ends
        .find(|&end| !solid.holds(end))
        .filter(|&end| hit(end).is_none());
    let end = end.unwrap_or(old);
    Vec2::new(end.x, end.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall(at: Vec3, turned: f32) -> Solid {
        let b = HitBox {
            center: [0.0, 100.0, 0.0],
            size: [100.0, 200.0, 20.0],
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        };
        Solid::new(
            &b,
            Mat4::from_rotation_translation(Quat::from_rotation_y(turned), at),
        )
    }

    #[test]
    fn one_slides_along_a_wall() {
        let walls = [wall(Vec3::ZERO, 0.0)];
        let from = Vec2::new(0.0, -46.0);
        assert_eq!(
            slide(&walls, from, Vec2::new(5.0, -5.0), 0.0),
            Vec2::new(5.0, -51.0)
        );
        let along = slide(&walls, from, Vec2::new(5.0, 5.0), 0.0);
        assert!(along.distance(Vec2::new(5.0, -46.0)) < 0.001, "{along}");
        // A corner stops, and what hangs high enough does not.
        let corner = [
            wall(Vec3::ZERO, 0.0),
            wall(Vec3::new(45.0, 0.0, -46.0), FRAC_PI_2),
        ];
        assert_eq!(
            slide(&corner, Vec2::new(-1.0, -46.0), Vec2::new(5.0, 5.0), 0.0),
            Vec2::new(-1.0, -46.0)
        );
        let above = [wall(Vec3::Y * 170.0, 0.0)];
        assert_eq!(
            slide(&above, from, Vec2::new(5.0, 5.0), 0.0),
            Vec2::new(5.0, -41.0)
        );
    }

    #[test]
    fn boxes_meet() {
        let one = wall(Vec3::ZERO, 0.0);
        assert!(one.meets(&wall(Vec3::new(90.0, 0.0, 0.0), 0.0)));
        assert!(!one.meets(&wall(Vec3::new(110.0, 0.0, 0.0), 0.0)));
        // Turned by 45 degrees its corner comes between.
        assert!(!one.meets(&wall(
            Vec3::new(0.0, 0.0, 60.0),
            std::f32::consts::FRAC_PI_4
        )));
        assert_eq!((one.top(), one.corners().count()), (200.0, 8));
    }
}
