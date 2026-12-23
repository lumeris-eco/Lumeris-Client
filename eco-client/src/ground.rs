//! Items that lie on the ground: squares with their picture that always face the camera.
//!
//! From eco.exe: where one lies `0x8ca430`, when it shows `0x8cae80`, its pictures `0x8cac90` and `0x8cb8d0`, the mouse
//! `0x8ca790`, `0x91b8a0` and `0x913510`, the label `0x8cb3a0`, picking up `0x91d410` and `0x8f5260`.

use crate::actor::Loader;
use crate::info::Texts;
use crate::loading::random;
use crate::look::Tables;
use crate::stock::name;
use crate::text::Text;
use crate::ui::Painter;
use eco_assets::map::Map;
use eco_assets::tex::Texture;
use eco_protocol::ground::Lying;
use eco_protocol::item::{IDENTIFIED, Item};
use eco_render::material::Context;
use eco_render::{Drawable, Renderer};
use glam::{Mat4, Vec2, Vec3};
use std::collections::{BTreeMap, HashMap};

/// Of a square.
const SIDE: f32 = 50.0;
const HIDDEN_SECONDS: f32 = 2.0;
/// The mouse takes what is this close to it, too (`0xcdb254`).
pub const AROUND: [(i32, i32); 5] = [(0, 0), (-12, -12), (12, -12), (-12, 12), (12, 12)];
/// Marks on the picture: it looks like something else, and it is locked.
pub const FUSED: u32 = 10_000_001;
pub const LOCKED: u32 = 10_000_006;
pub const LOCK: u32 = 0x200;
const LABEL_WIDTH: i32 = 180;

struct Thing {
    lying: Lying,
    at: Vec3,
    shown: bool,
    seconds: f32,
    /// The picture and its marks, once they are loaded.
    squares: Vec<Drawable>,
}

#[derive(Default)]
pub struct Ground {
    things: BTreeMap<u32, Thing>,
    /// None as long as it is loading, or if there is none.
    pictures: HashMap<u32, Option<Texture>>,
}

/// It holds a player who possesses it.
fn possessed(id: u32) -> bool {
    (1_000_000_001..2_000_000_000).contains(&id)
}

/// How many cells away one can be.
pub fn range(id: u32) -> i32 {
    if possessed(id) { 2 } else { 3 }
}

/// The pictures of an item, the later ones over the others. None if it is not known.
fn pictures(lying: &Lying, tables: &Tables) -> Option<Vec<u32>> {
    let row = tables.items.get(&lying.kind)?;
    let marks = [
        lying.fused.then_some(FUSED),
        row.mark,
        (lying.flags & LOCK != 0).then_some(LOCKED),
    ];
    Some(
        [Some(row.icon)]
            .into_iter()
            .chain(marks)
            .flatten()
            .collect(),
    )
}

/// Breaks lines that are too wide, wherever that is (`0x994750`).
fn wrapped(text: &str, font: &Text, width: i32) -> String {
    let mut all = String::new();
    let mut x = 0;
    for c in text.chars() {
        let wide = if c == '\n' { 0 } else { font.advance(c) };
        if c == '\n' || x + wide > width {
            x = 0;
            if c != '\n' {
                all.push('\n');
            }
        }
        x += wide;
        all.push(c);
    }
    all
}

impl Ground {
    /// On another map.
    pub fn clear(&mut self) {
        self.things.clear();
    }

    /// `known`: whether the one who dropped it is there.
    pub fn appear(&mut self, lying: Lying, map: &Map, known: bool) {
        let (x, z) = map.centre((lying.cell.0.into(), lying.cell.1.into()));
        // The height is that of the middle, wherever it lies in the cell then.
        let y = map.ground(x, z) + SIDE / 2.0;
        let [dx, dz] = [(); 2].map(|()| random(100) as f32 - 50.0);
        let thing = Thing {
            at: Vec3::new(x + dx, y, z + dz),
            shown: known && !lying.waits,
            seconds: 0.0,
            squares: Vec::new(),
            lying,
        };
        self.things.insert(thing.lying.id, thing);
    }

    pub fn vanish(&mut self, id: u32) {
        self.things.remove(&id);
    }

    /// `there`: whether the one who dropped it is there, and has not fallen yet.
    pub fn update(&mut self, dt: f32, there: impl Fn(u32) -> bool) {
        for thing in self.things.values_mut() {
            thing.seconds += dt;
            thing.shown |= !there(thing.lying.source) || thing.seconds >= HIDDEN_SECONDS;
        }
    }

    /// Takes a picture that this has asked for, or gives it back.
    pub fn loaded(&mut self, id: u32, picture: Option<Texture>) -> Option<Option<Texture>> {
        match self.pictures.get_mut(&id) {
            Some(slot) if slot.is_none() => *slot = picture,
            _ => return Some(picture),
        }
        None
    }

    /// Puts the squares where they are seen from `facing`, and gives them in the order they are drawn.
    pub fn place(
        &mut self,
        facing: Mat4,
        tables: &Tables,
        loader: &Loader,
        renderer: &Renderer,
    ) -> Vec<&Drawable> {
        for thing in self.things.values_mut().filter(|t| t.squares.is_empty()) {
            let ids = pictures(&thing.lying, tables).unwrap_or_default();
            for &id in &ids {
                self.pictures.entry(id).or_insert_with(|| {
                    loader.icon(id);
                    None
                });
            }
            let all = ids.iter().map(|id| self.pictures.get(id)?.as_ref());
            let context = Context::flat(Some(200), true, false);
            let square = |p| renderer.flat(p, &context, [255; 3], 1);
            let all: Option<Vec<_>> = all.collect();
            thing.squares = all.unwrap_or_default().into_iter().map(square).collect();
        }
        let shown = self.things.values().filter(|t| t.shown);
        shown
            .flat_map(|thing| {
                let place = Mat4::from_translation(thing.at)
                    * Mat4::from_mat3(glam::Mat3::from_mat4(facing))
                    * Mat4::from_scale(Vec3::splat(SIDE));
                for square in &thing.squares {
                    renderer.set_bones(square, &[place], 1.0);
                }
                &thing.squares
            })
            .collect()
    }

    /// The nearest one on the line from `eye` along `way`.
    fn hit(&self, eye: Vec3, way: Vec3, facing: Mat4, tables: &Tables) -> Option<u32> {
        let (right, up, ahead) = (facing.x_axis, facing.y_axis, facing.z_axis);
        let (right, up, ahead) = (right.truncate(), up.truncate(), ahead.truncate());
        let known = |t: &&Thing| t.shown && tables.items.contains_key(&t.lying.kind);
        let hits = self.things.values().filter(known).filter(|thing| {
            let far = (thing.at - eye).dot(ahead) / way.dot(ahead);
            let off = eye + way * far - thing.at;
            far > 0.0 && off.dot(right).abs().max(off.dot(up).abs()) <= SIDE / 2.0
        });
        let away = |t: &&Thing| t.at.distance_squared(eye);
        let nearest = hits.min_by(|a, b| away(a).total_cmp(&away(b)));
        nearest.map(|t| t.lying.id)
    }

    /// The one under the mouse or right beside it. `rays`: the lines from `eye` through [`AROUND`].
    pub fn under(
        &self,
        eye: Vec3,
        rays: impl IntoIterator<Item = Vec3>,
        facing: Mat4,
        tables: &Tables,
    ) -> Option<u32> {
        let mut rays = rays.into_iter();
        rays.find_map(|way| self.hit(eye, way, facing, tables))
    }

    pub fn cell(&self, id: u32) -> Option<(i32, i32)> {
        let (x, y) = self.things.get(&id)?.lying.cell;
        Some((x.into(), y.into()))
    }

    pub fn at(&self, id: u32) -> Option<Vec3> {
        Some(self.things.get(&id)?.at)
    }

    /// Kind and word of an item that holds a player.
    pub fn word(&self, id: u32) -> Option<(u32, &str)> {
        let lying = &self.things.get(&id).filter(|_| possessed(id))?.lying;
        Some((lying.kind, &lying.comment))
    }

    /// Where the label of one hangs, if it has one.
    pub fn top(&self, id: u32, facing: Mat4) -> Option<Vec3> {
        let thing = self.things.get(&id).filter(|t| !t.squares.is_empty())?;
        Some(thing.at + facing.y_axis.truncate() * SIDE / 2.0)
    }

    fn text(&self, id: u32, tables: &Tables, texts: &Texts) -> Option<String> {
        let lying = &self.things.get(&id)?.lying;
        let whose = possessed(id);
        let item = Item {
            kind: lying.kind,
            flags: if whose {
                IDENTIFIED
            } else {
                lying.flags & IDENTIFIED
            },
            ..Default::default()
        };
        let name = name(&item, tables, texts);
        Some(match lying.count {
            _ if whose => {
                let what = texts.get("GAME_POSSESS_ITEM");
                let comment = Some(&lying.comment).filter(|c| !c.is_empty());
                let comment = comment.map_or_else(String::new, |c| format!("\n{c}"));
                format!("{name}\n{what}{comment}")
            }
            n if n > 1 && item.flags != 0 => format!("{name} ({n})"),
            _ => name,
        })
    }

    pub fn label(&self, id: u32, at: Vec2, painter: &mut Painter, tables: &Tables, texts: &Texts) {
        let Some(text) = self.text(id, tables, texts) else {
            return;
        };
        let font = &painter.small;
        let all = wrapped(&text, font, LABEL_WIDTH);
        let half = font.size(&text).0.min(LABEL_WIDTH) / 2;
        let ((w, h), line) = (font.size(&all), font.line());
        let (left, top) = ((at.x - half as f32) as i32, at.y as i32);
        let room = line + 3;
        painter.bubble(
            [left - 16, top - room, left + w + 16, top + h + room],
            0x80FF_FFFF,
        );
        // The text is in the middle of the box less 16 on each side.
        let first = top + (h + 2 * room - 32 - h) / 2 + 16 - room;
        for (i, line_text) in all.split('\n').enumerate() {
            let x = left + (w - painter.small.width(line_text)) / 2;
            let y = first + i as i32 * line;
            let (ui, small) = (&mut painter.ui, &mut painter.small);
            small.draw(ui, (x, y), line_text, u32::MAX, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenery::Land;
    use std::path::Path;

    fn lying(id: u32, waits: bool) -> Lying {
        Lying {
            id,
            kind: 10_000_103,
            cell: (127, 95),
            count: 3,
            source: 10,
            waits,
            comment: "Hello".into(),
            flags: IDENTIFIED | LOCK,
            fused: true,
        }
    }

    #[test]
    fn lies_shows_and_is_hit() {
        let data = Path::new("../../data");
        let map = Land::load(data, 10_023_000).unwrap().map;
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let mut ground = Ground::default();
        ground.appear(lying(5, false), &map, true);
        ground.appear(lying(6, true), &map, true);
        ground.appear(lying(7, false), &map, false);
        let shown = |g: &Ground| g.things.values().map(|t| t.shown).collect::<Vec<_>>();
        assert_eq!(shown(&ground), [true, false, false]);
        ground.update(1.9, |_| true);
        assert_eq!(shown(&ground), [true, false, false]);
        ground.update(0.2, |_| true);
        assert_eq!(shown(&ground), [true; 3]);
        ground.vanish(6);
        ground.vanish(7);

        let at = ground.things[&5].at;
        let (x, z) = map.centre((127, 95));
        assert!((at.x - x).abs() <= 50.0 && (at.z - z).abs() <= 50.0);
        assert_eq!(at.y, map.ground(x, z) + 25.0);
        let eye = at - Vec3::Z * 500.0;
        let hit = |x: f32, y: f32| {
            let way = Vec3::new(x, y, 500.0);
            ground.hit(eye, way, Mat4::IDENTITY, &tables)
        };
        assert_eq!(hit(24.0, -24.0), Some(5));
        assert_eq!((hit(26.0, 0.0), hit(0.0, 26.0)), (None, None));
        let rays = [Vec3::new(30.0, 0.0, 500.0), Vec3::new(18.0, 0.0, 500.0)];
        assert_eq!(ground.under(eye, rays, Mat4::IDENTITY, &tables), Some(5));
        assert_eq!(ground.cell(5), Some((127, 95)));

        let name = &tables.items[&10_000_103].name;
        let text = |g: &Ground, id| g.text(id, &tables, &texts).unwrap();
        assert_eq!(text(&ground, 5), format!("{name} (3)"));
        ground.appear(lying(1_000_000_001, false), &map, true);
        assert_eq!(
            text(&ground, 1_000_000_001),
            format!("{name}\nPossession Item\nHello")
        );
        assert_eq!((range(5), range(1_000_000_001)), (3, 2));
    }

    #[test]
    fn pictures_and_marks() {
        let tables = Tables::open(Path::new("../../data")).unwrap();
        let icon = tables.items[&10_000_103].icon;
        let ids = pictures(&lying(1, false), &tables);
        assert_eq!(ids.unwrap(), [icon, FUSED, LOCKED]);
        let marked = |mark| {
            tables
                .items
                .values()
                .filter(|i| i.mark == Some(mark))
                .count()
        };
        let marks = [10_000_004, 10_000_007, 10_000_008].map(marked);
        assert!(marks[0] > 0 && marks[1] > 0, "{marks:?}");
    }

    #[test]
    fn long_labels_break() {
        let font = Text::open(crate::text::SMALL).unwrap();
        let all = wrapped(&"a".repeat(100), &font, LABEL_WIDTH);
        assert!(all.contains('\n') && font.size(&all).0 <= LABEL_WIDTH);
        assert_eq!(wrapped("a\nb", &font, LABEL_WIDTH), "a\nb");
    }
}
