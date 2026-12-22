//! What one sees of a map besides those who walk there: ground, sky, and the objects on it.
//!
//! From eco.exe: loading `0x8a61d0`, placed objects `0x8ad3e0`, `0x8ad9f0` and `0x8adfa0`, loose ones `0x8a1710`,
//! `0x8a1e10` and `0x8a2250`, sky `0x8b3810`, moving water `0x9a25e0` and `0x9bb2b0`.

use crate::character::{Archives, Loaded, Piece, crosses, wrap};
use crate::look::{cell, number};
use crate::net::invalid;
use eco_assets::anim::{Clip, parse_clip};
use eco_assets::archive::Archive;
use eco_assets::ese::{Environment, parse_ese};
use eco_assets::map::{Map, parse_map};
use eco_assets::mapobj::{parse_kinds, parse_objects};
use eco_assets::mof::parse_mof;
use eco_assets::mrb::{HitBox, Name, Skeleton};
use eco_assets::table::parse_table;
use eco_render::pose::Pose;
use eco_render::{Drawable, Layers, Renderer};
use glam::{Mat4, Quat, Vec3};
use std::collections::BTreeMap;
use std::io::Result;
use std::path::Path;

/// Of an object that hides the player.
const FAINT: f32 = 0.3;

/// A place where a model stands.
struct Spot {
    matrix: Mat4,
    /// Drawn however far away.
    always: bool,
    /// Never see-through.
    solid: bool,
}

struct Model {
    skeleton: Skeleton,
    boxes: Vec<HitBox>,
    pieces: Vec<Piece>,
    clip: Option<Clip>,
}

impl From<Loaded> for Model {
    fn from(loaded: Loaded) -> Self {
        let skinned = loaded
            .pieces
            .first()
            .is_some_and(|p| !p.mesh.palette.is_empty());
        Self {
            clip: skinned.then(|| parse_clip(&loaded.file)).flatten(),
            skeleton: loaded.skeleton,
            boxes: loaded.boxes,
            pieces: loaded.pieces,
        }
    }
}

/// A model and everywhere it stands.
struct Group {
    model: Model,
    spots: Vec<Spot>,
}

/// A map as it is in the files.
pub struct Land {
    pub map: Map,
    pub environment: Environment,
    /// The way its light travels (`0x8bc260`).
    pub light: Vec3,
    ground: Vec<Piece>,
    /// Those on cells, and those that stand anywhere.
    groups: [Vec<Group>; 2],
    /// Each with its speed in degrees per second.
    sky: Vec<(Model, f32)>,
}

/// The number whose files a map uses: another one if it is a copy (`0x95f099c`).
fn source(names: &[Vec<String>], id: u32) -> u32 {
    let row = names.iter().find(|row| number(row, 0) == id);
    let other = row.map(|row| number(row, 3));
    other.filter(|&n| n > 0).unwrap_or(id)
}

/// Three numbers of the row for `id`.
fn vector(rows: &[Vec<String>], id: u32) -> Option<Vec3> {
    let row = rows.iter().find(|row| number(row, 0) == id)?;
    let part = |i| cell(row, i).parse().unwrap_or(0.0);
    Some(Vec3::new(part(1), part(2), part(3)))
}

/// Makes a map darker or more colourful than its files say (`0x9a23b0`).
fn tint<'a>(pieces: impl IntoIterator<Item = &'a mut Piece>, by: Option<Vec3>) {
    let Some(by) = by else { return };
    for piece in pieces {
        for (part, by) in piece.material.ambient.iter_mut().zip(by.to_array()) {
            *part *= by;
        }
    }
}

impl Land {
    /// Takes seconds; not for the thread that draws.
    pub fn load(data: &Path, id: u32) -> Result<Self> {
        let mut tables = Archive::open(&data.join("xls/table"))?;
        let mut table = |name: &str| {
            let bytes = tables.read(name)?;
            Ok::<_, std::io::Error>(bytes.map(|b| parse_table(&b)).unwrap_or_default())
        };
        let tints = table("aftermapambient.csv")?;
        // Copies of some kinds have the row of the first one (`0x8a7a20`).
        let (kind, first) = (id / 10_000_000, id / 1000 * 1000);
        let placed = matches!(kind, 5 | 6 | 11 | 12);
        let [placed_tint, tint_by] =
            [placed, placed || kind == 8].map(|r| vector(&tints, if r { first } else { id }));
        let id = source(&table("mapname.csv")?, id);
        let lights = table("light_dir.csv")?;
        let light = [id, id / 1000 * 1000, 0];
        let light = light.into_iter().find_map(|id| vector(&lights, id));
        let light = light
            .unwrap_or(eco_render::material::LIGHT)
            .normalize_or_zero();
        // Copies of a map without files of their own have those of the first one.
        let ids = [
            Some(id),
            (!id.is_multiple_of(1000)).then_some(id / 1000 * 1000),
        ];
        let file = |kind: &str| {
            let mut archive = Archive::open(&data.join("map").join(kind))?;
            for id in ids.iter().flatten() {
                if let Some(bytes) = archive.read(format!("{id:08}.{kind}"))? {
                    return Ok(Some(bytes));
                }
            }
            Ok::<_, std::io::Error>(None)
        };
        let mut archives = Archives::open(data)?;
        let mut map = file("map")?
            .and_then(|bytes| parse_map(&bytes))
            .ok_or_else(|| invalid(format!("map {id}: tidak ada atau rusak")))?;
        let environment = file("ese")?.and_then(|bytes| parse_ese(&bytes));
        let environment = environment.unwrap_or_default();

        let ground = ids.iter().flatten();
        let ground = ground.map(|id| archives.load(&format!("{id:08}.TXT"), 0));
        let ground = ground.reduce(|first, second| first.or(second));
        // The dreams that new characters start in have none.
        let ground = ground.and_then(|g| g.inspect_err(|e| eprintln!("Tanah: {e}")).ok());

        let mut kinds = Archive::open(&data.join("map/otl"))?
            .read("base.otl")?
            .and_then(|bytes| parse_kinds(&bytes))
            .unwrap_or_default();
        kinds.extend(
            file("otl")?
                .and_then(|b| parse_kinds(&b))
                .unwrap_or_default(),
        );
        let mut models = Models::default();
        let objects = file("mod")?.and_then(|bytes| parse_objects(&bytes));
        for object in objects.unwrap_or_default() {
            let Some(kind) = kinds.get(&object.kind) else {
                continue;
            };
            let Some(spots) = models.spots(&mut archives, 0, &kind.model) else {
                continue;
            };
            let (position, angle) = kind.place(&object, &map);
            spots.push(Spot {
                matrix: Mat4::from_rotation_translation(
                    Quat::from_rotation_y(angle),
                    position.into(),
                ),
                always: kind.always(),
                solid: kind.solid(),
            });
            kind.close(&object, &mut map);
        }
        let loose = file("mof")?.and_then(|bytes| parse_mof(&bytes));
        for (name, pieces) in loose.unwrap_or_default() {
            let Some(spots) = models.spots(&mut archives, 1, &name) else {
                continue;
            };
            spots.extend(pieces.iter().map(|p| Spot {
                matrix: Mat4::from_scale_rotation_translation(
                    p.scale.into(),
                    Quat::from_array(p.rotation),
                    p.position.into(),
                ),
                always: p.always(),
                solid: p.solid(),
            }));
        }

        let mut groups = models.groups();
        for (groups, by) in groups.iter_mut().zip([placed_tint, tint_by]) {
            tint(groups.iter_mut().flat_map(|g| &mut g.model.pieces), by);
        }
        let mut ground = ground.map(|g| g.pieces).unwrap_or_default();
        tint(&mut ground, tint_by);

        // One after the other: the order of the meshes counts, as there is no depth.
        let mut sky = Vec::new();
        if let Some(s) = environment.sky.as_ref().filter(|_| environment.open_sky) {
            let speeds = [0.0].into_iter().chain(s.speeds);
            for (name, speed) in s.models.iter().zip(speeds).filter(|(n, _)| !n.is_empty()) {
                let name = String::from_utf8_lossy(name);
                match archives.load(&format!("{name}.txt"), sky.len() as u32 * 1000) {
                    Ok(model) => sky.push((model.into(), speed)),
                    Err(e) => eprintln!("Langit {name}: {e}"),
                }
            }
        }
        Ok(Self {
            map,
            environment,
            light,
            ground,
            groups,
            sky,
        })
    }

    pub fn upload(&self, renderer: &Renderer) -> Scenery {
        let group = |group: &Group| {
            let (model, count) = (&group.model, group.spots.len());
            let pieces = model
                .pieces
                .iter()
                .map(|p| match p.mesh.palette.is_empty() {
                    true => vec![p.upload(renderer, count)],
                    false => (0..count).map(|_| p.upload(renderer, 1)).collect(),
                });
            Shown {
                drawables: pieces.collect(),
                seen: Vec::new(),
            }
        };
        let once = |pieces: &[Piece]| {
            let drawables = pieces.iter().map(|p| {
                let drawable = p.upload(renderer, 1);
                let count = p.mesh.palette.len().max(1);
                renderer.set_bones(&drawable, &vec![Mat4::IDENTITY; count], 1.0);
                drawable
            });
            drawables.collect::<Vec<_>>()
        };
        Scenery {
            ground: once(&self.ground),
            groups: self
                .groups
                .each_ref()
                .map(|g| g.iter().map(group).collect()),
            sky: self.sky.iter().map(|(m, _)| once(&m.pieces)).collect(),
            time: 0.0,
        }
    }
}

/// Models by queue and name; None for one that cannot be loaded.
#[derive(Default)]
struct Models(BTreeMap<(usize, Name), Option<Group>>);

impl Models {
    fn spots(
        &mut self,
        archives: &mut Archives,
        queue: usize,
        name: &Name,
    ) -> Option<&mut Vec<Spot>> {
        let group = self.0.entry((queue, name.clone())).or_insert_with(|| {
            let name = String::from_utf8_lossy(name);
            let model = archives.load(&format!("{name}.TXT"), 0);
            let model = model.inspect_err(|e| eprintln!("Benda {name} dilewati: {e}"));
            Some(Group {
                model: model.ok()?.into(),
                spots: Vec::new(),
            })
        });
        Some(&mut group.as_mut()?.spots)
    }

    fn groups(self) -> [Vec<Group>; 2] {
        let mut groups = [Vec::new(), Vec::new()];
        for ((queue, _), group) in self.0 {
            groups[queue].extend(group);
        }
        groups
    }
}

struct Shown {
    /// By piece: one for all copies, or one for each if the piece has bones.
    drawables: Vec<Vec<Drawable>>,
    /// Which spots are in sight, and whether they are see-through.
    seen: Vec<(usize, bool)>,
}

/// A map that is ready to be drawn; goes with the [`Land`] it was made from.
pub struct Scenery {
    ground: Vec<Drawable>,
    groups: [Vec<Shown>; 2],
    sky: Vec<Vec<Drawable>>,
    /// Since the map is there.
    time: f32,
}

/// Who looks at a map, and from where.
pub struct Sight {
    pub player: Vec3,
    pub target: Vec3,
    pub eye: Vec3,
    /// How far objects are drawn.
    pub range: f32,
    /// The view up to there and as far as the camera sees.
    pub near: Mat4,
    pub far: Mat4,
}

fn corners(b: &HitBox) -> [Vec3; 8] {
    let axes = b.axes.map(Vec3::from);
    std::array::from_fn(|i| {
        let sides = (0..3).map(|k| {
            let side = if i >> k & 1 == 0 { -0.5 } else { 0.5 };
            axes[k] * b.size[k] * side
        });
        Vec3::from(b.center) + sides.sum::<Vec3>()
    })
}

/// Whether a box with these corners may be in the picture: not all of it is beyond the same edge.
fn in_view(view: Mat4, corners: impl Iterator<Item = Vec3> + Clone) -> bool {
    let clip = corners.map(|c| view * c.extend(1.0));
    let beyond = |edge: fn(glam::Vec4) -> f32| clip.clone().all(|c| edge(c) < 0.0);
    !(beyond(|c| c.w + c.x)
        || beyond(|c| c.w - c.x)
        || beyond(|c| c.w + c.y)
        || beyond(|c| c.w - c.y)
        || beyond(|c| c.z)
        || beyond(|c| c.w - c.z))
}

fn inside(boxes: &[HitBox], point: Vec3) -> bool {
    boxes.iter().any(|b| {
        let from = point - Vec3::from(b.center);
        let mut axes = b.axes.iter().zip(b.size);
        axes.all(|(axis, size)| from.dot((*axis).into()).abs() <= size / 2.0)
    })
}

impl Sight {
    /// None out of sight, or else whether it is see-through because it hides the player.
    fn of(&self, model: &Model, spot: &Spot) -> Option<bool> {
        let at = |b: &HitBox| corners(b).map(|c| spot.matrix.transform_point3(c));
        let boxes = &model.boxes;
        let seen = match spot.always {
            true => boxes.iter().any(|b| in_view(self.far, at(b).into_iter())),
            // One without boxes is only too far away or not.
            false => {
                spot.matrix.w_axis.truncate().distance_squared(self.player)
                    <= self.range * self.range
                    && (boxes.is_empty() || in_view(self.near, boxes.iter().flat_map(at)))
            }
        };
        seen.then(|| {
            let root = spot.matrix;
            !spot.solid
                && (crosses(boxes, root, self.target, self.eye - self.target)
                    || inside(boxes, root.inverse().transform_point3(self.target)))
        })
    }
}

/// How far a picture has moved over its mesh after `time` seconds, for the names in the effects 9301 and 9302: one
/// length in so many frames.
fn movement(name: &[u8], time: f32) -> [f32; 2] {
    let frames = time * 30.0;
    let swing = |length: f32| {
        const SWING: [f32; 7] = [0.0, -0.015, -0.035, -0.05, -0.035, -0.015, 0.0];
        let step = frames % (6.0 * length) / length;
        let i = (step as usize).min(5);
        [0.0, SWING[i] + (SWING[i + 1] - SWING[i]) * step.fract()]
    };
    let back_and_forth = |far: f32| [0.0, far * (1.0 - frames % 120.0 / 60.0).abs()];
    match name.to_ascii_lowercase().as_slice() {
        b"va-[120f]" => return swing(20.0),
        b"va-[090f]" => return swing(15.0),
        b"va-[060f]" => return back_and_forth(0.2),
        b"va+[060f]" => return back_and_forth(-0.2),
        b"vs+[1800f]" => {
            let on = Some(frames % 1800.0).filter(|&f| f < 900.0);
            return [0.0, on.unwrap_or(0.0) / 150.0];
        }
        _ => {}
    }
    let along = |axis: u8| {
        let mut starts = name.windows(2).enumerate();
        let found =
            starts.find(|(_, w)| w[0].eq_ignore_ascii_case(&axis) && matches!(w[1], b'+' | b'-'));
        let (i, way) = found.map(|(i, w)| (i + 2, w[1]))?;
        let digits = name[i..].iter().skip_while(|&&c| c == b'[');
        let digits = digits.take_while(|c| c.is_ascii_digit());
        let length = digits.fold(0.0, |n, c| n * 10.0 + f32::from(c - b'0'));
        let moved = (frames / length).fract();
        (length > 0.0).then_some(if way == b'-' { -moved } else { moved })
    };
    [along(b'U').unwrap_or(0.0), along(b'V').unwrap_or(0.0)]
}

impl Scenery {
    pub fn update(&mut self, dt: f32, land: &Land, sight: &Sight, renderer: &Renderer) {
        self.time += dt;
        let time = self.time;
        let flow = |piece: &Piece, drawables: &[Drawable]| {
            if !piece.movement.is_empty() {
                let offset = movement(&piece.movement, time);
                drawables
                    .iter()
                    .for_each(|d| renderer.move_picture(d, offset));
            }
        };
        for (piece, drawable) in land.ground.iter().zip(&self.ground) {
            flow(piece, std::slice::from_ref(drawable));
        }
        for ((model, speed), drawables) in land.sky.iter().zip(&self.sky) {
            let turned = Mat4::from_rotation_y((speed * time).to_radians());
            for (piece, drawable) in model.pieces.iter().zip(drawables) {
                let count = piece.mesh.palette.len().max(1);
                renderer.set_bones(drawable, &vec![turned; count], 1.0);
                flow(piece, std::slice::from_ref(drawable));
            }
        }
        let groups = land.groups.iter().flatten();
        for (group, shown) in groups.zip(self.groups.iter_mut().flatten()) {
            let Group { model, spots } = group;
            shown.seen.clear();
            let seen = spots.iter().enumerate();
            shown
                .seen
                .extend(seen.filter_map(|(i, s)| Some((i, sight.of(model, s)?))));
            let places = |faint: bool| {
                let these = shown.seen.iter().filter(|(_, f)| *f == faint);
                these.map(|&(i, _)| spots[i].matrix).collect::<Vec<_>>()
            };
            let (solid, faint) = (places(false), places(true));
            let clip = model.clip.as_ref();
            let clip = clip.map(|c| (c, wrap(time * 1000.0, c.end())));
            for (piece, drawables) in model.pieces.iter().zip(&mut shown.drawables) {
                flow(piece, drawables);
                if piece.mesh.palette.is_empty() {
                    renderer.set_copies(&mut drawables[0], &solid, &faint, FAINT);
                    continue;
                }
                drawables
                    .iter_mut()
                    .for_each(|d| renderer.show(d, false, false));
                for &(i, faint) in &shown.seen {
                    let pose = Pose::new(&model.skeleton, clip, spots[i].matrix);
                    let bones = pose.palette(&model.skeleton, &piece.mesh);
                    renderer.set_bones(&drawables[i], &bones, if faint { FAINT } else { 1.0 });
                    renderer.show(&mut drawables[i], true, faint);
                }
            }
        }
    }

    /// Without those who walk there.
    pub fn layers(&self, land: &Land) -> Layers<'_> {
        let ground = land.ground.iter().zip(&self.ground);
        let (over, ground): (Vec<_>, Vec<_>) =
            ground.partition(|(piece, _)| piece.mesh.name.starts_with(b"TR_"));
        let drawables = |pairs: Vec<(_, _)>| pairs.into_iter().map(|(_, d)| d).collect();
        Layers {
            sky: self.sky.iter().flatten().collect(),
            ground: drawables(ground),
            characters: Vec::new(),
            objects: self.groups.each_ref().map(|groups| {
                let drawables = groups.iter().flat_map(|g| &g.drawables);
                drawables.flatten().collect()
            }),
            fading: Vec::new(),
            over: drawables(over),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use crate::character::Wardrobe;
    use crate::viewer::tests as viewer;
    use eco_render::{MapView, outline_width};

    /// Set `ECO_MAPS` to a file name to keep the pictures (raw BGRA, 1024x768 each).
    #[test]
    fn maps_are_drawn() {
        let data = Path::new("../../data");
        let mut wardrobe = Wardrobe::open(data).unwrap();
        let renderer = viewer::renderer(&mut wardrobe);
        let target = viewer::picture(&renderer);
        let (mut pictures, mut blacks) = (Vec::new(), Vec::new());
        for (id, cell, meshes, objects) in [
            (10_015_000, (113, 74), 56, [578, 2650]),
            (10_023_000, (127, 95), 184, [702, 255]),
        ] {
            let land = Land::load(data, id).unwrap();
            assert_eq!(land.ground.len(), meshes);
            let count = |g: &Vec<Group>| g.iter().map(|g| g.spots.len()).sum::<usize>();
            assert_eq!(land.groups.each_ref().map(count), objects);
            let mut scenery = land.upload(&renderer);
            let (x, z) = land.map.centre(cell);
            let player = Vec3::new(x, land.map.ground(x, z), z);
            let mut camera = Camera::new();
            camera.enter(land.environment.open_sky);
            camera.follow(player, 140.0);
            let (aspect, eye) = (4.0 / 3.0, camera.eye());
            let range = 12_000.0;
            let far = camera.matrix(aspect, None);
            let sight = Sight {
                player,
                target: camera.target(),
                eye,
                range,
                near: camera.matrix(aspect, Some(range + eye.distance(player))),
                far,
            };
            scenery.update(1.0, &land, &sight, &renderer);
            let view = MapView {
                view_projection: far,
                sky: camera.sky(aspect),
                shadow: camera.shadow(player, aspect, 3000.0),
                outline: outline_width(camera.distance()),
                fog: land.environment.fog,
                light: land.light,
            };
            renderer.draw_map(&target, &view, scenery.layers(&land), &[]);
            let picture = viewer::read_back(&renderer, &target);
            let black = picture.chunks(4).filter(|c| c[..3] == [0; 3]).count();
            blacks.push(black);
            pictures.extend(picture);
        }
        if let Some(path) = std::env::var_os("ECO_MAPS") {
            std::fs::write(path, pictures).unwrap();
        }
        assert!(blacks.iter().all(|&n| n < 70_000), "{blacks:?}");
        // A dream: nothing below the feet, but one can stand there.
        let dream = Land::load(data, 30_203_000).unwrap();
        assert!(dream.ground.is_empty() && dream.map.stand((15, 20), true));
    }

    #[test]
    fn water_flows() {
        assert_eq!(movement(b"V-[060f]", 0.5), [0.0, -0.25]);
        assert_eq!(movement(b"U+[240f]", 10.0), [0.25, 0.0]);
        assert_eq!(movement(b"UV[U-720,V+480]", 4.0), [-1.0 / 6.0, 0.25]);
        assert!((movement(b"Va-[120f]", 5.0)[1] + 0.025).abs() < 1e-5);
        assert_eq!(movement(b"Vs+[030f]", 5.0), [0.0; 2]);
        assert!((movement(b"Va-[090f]", 0.5)[1] + 0.015).abs() < 1e-5);
        assert_eq!(movement(b"Va-[060f]", 0.0), [0.0, 0.2]);
        assert_eq!(movement(b"Va+[060f]", 3.0), [0.0, -0.1]);
        assert_eq!(movement(b"Vs+[1800f]", 15.0), [0.0, 3.0]);
        assert_eq!(movement(b"Vs+[1800f]", 45.0), [0.0; 2]);
    }

    #[test]
    fn boxes_out_of_the_picture() {
        let view = Mat4::from_scale(Vec3::new(1.0, 1.0, 0.1));
        let at = |x: f32, z: f32| [Vec3::new(x, 0.0, z), Vec3::new(x + 1.0, 1.0, z + 1.0)];
        for (x, z, seen) in [
            (0.0, 1.0, true),
            (-1.5, 1.0, true),
            (2.0, 1.0, false),
            (0.0, 11.0, false),
        ] {
            assert_eq!(in_view(view, at(x, z).into_iter()), seen, "{x} {z}");
        }
    }
}
