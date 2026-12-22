//! What a line meets first in a map: for the camera, the mouse and the sun.
//!
//! From eco.exe: `0x527d50` and `0x52bc20`, with the same result as its way from leaf to leaf.

use eco_assets::dgp::Wall;
use glam::Vec3;

/// Whether a line comes through a box.
fn crosses(wall: &Wall, from: Vec3, way: Vec3, length: f32) -> bool {
    let room = Vec3::splat(0.01);
    let a = (Vec3::from(wall.low) - room - from) / way;
    let b = (Vec3::from(wall.high) + room - from) / way;
    a.min(b).max_element().max(0.0) <= a.max(b).min_element().min(length)
}

/// How far away a triangle is that shows its front, along `way` of length 1.
fn meets(corners: &[[f32; 3]; 3], from: Vec3, way: Vec3) -> Option<f32> {
    let [a, b, c] = corners.map(Vec3::from);
    let (ab, ac) = (b - a, c - a);
    let normal = ab.cross(ac);
    if normal.length_squared() < 1e-6 {
        return None;
    }
    let normal = normal.normalize();
    let (against, height) = (normal.dot(way), normal.dot(from - a));
    let across = way.cross(ac);
    let det = across.dot(ab);
    if against >= 0.0 || height < 0.0 || det <= 0.001 {
        return None;
    }
    let u = (from - a).dot(across);
    let v = way.dot((from - a).cross(ab));
    (u >= 0.0 && v >= 0.0 && u + v <= det).then_some(-height / against)
}

/// How far one gets from `from` along `way`, which has length 1. None if nothing is there within `length`.
pub fn hit(walls: &[Wall], from: Vec3, way: Vec3, length: f32) -> Option<f32> {
    let near = walls.iter().filter(|w| crosses(w, from, way, length));
    let hits = near.flat_map(|w| w.triangles.iter().filter_map(|t| meets(t, from, way)));
    hits.filter(|&t| t <= length).min_by(f32::total_cmp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenery::Land;
    use std::path::Path;

    #[test]
    fn the_ground_is_where_the_map_has_it() {
        let land = Land::load(Path::new("../../data"), 10_023_000).unwrap();
        assert!(!land.walls.is_empty());
        let (x, z) = land.map.centre((139, 136));
        let from = Vec3::new(x, 1000.0, z);
        let far = hit(&land.walls, from, -Vec3::Y, 5000.0).unwrap();
        assert!((1000.0 - far - land.map.ground(x, z)).abs() < 10.0, "{far}");
        assert_eq!(hit(&land.walls, from, -Vec3::Y, far - 1.0), None);
        assert_eq!(hit(&land.walls, from, Vec3::Y, 5000.0), None);
    }
}
