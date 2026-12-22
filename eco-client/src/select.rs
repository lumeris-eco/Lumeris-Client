//! The character select screen in 3D: its room, its camera, and where the account's characters stand and walk.
//!
//! From eco.exe: camera `0x672a60`, placing `0x671b90`, each frame `0x671300` and `0x6734b0`, turning `0x9014c0` and
//! `0x931770`, picking `0x8e6010`, `0x519070` and `0x50b300`, drawing `0x671160` and `0x6730e0`.

use crate::character::{Character, Wardrobe};
use crate::look::Motions;
use crate::net::invalid;
use crate::select_ui::Pose;
use eco_assets::mrb::HitBox;
use eco_protocol::login;
use eco_render::{Drawable, Renderer};
use glam::camera::lh::{proj::directx, view::look_at_mat4};
use glam::{Mat4, Quat, Vec3};
use std::io::Result;

const SLOTS: usize = 4;
const ROOM: &str = "C_SEL_ROOM.TXT";
const EYE: Vec3 = Vec3::new(0.0, 175.0, -650.0);
/// Units per second.
const WALK_SPEED: f32 = 200.0;
/// Motions of the figure in an empty slot: selected and not.
const EMPTY_MOTIONS: [&str; 2] = ["113", "135"];
/// A character cannot be seen for this long after it is loaded: it fades in for 0.7 seconds, and this screen does not
/// draw those that are not all there (`0x8fa2d0`, `0x8ea090`).
const UNSEEN: f32 = 0.7 * 0.99;
const DEGREES: f32 = 57.295_776;

/// The camera never moves.
fn view() -> Mat4 {
    // Not aimed at anything: the client takes half of a dot product for the angle.
    let d = EYE.normalize();
    let (sin, cos) = (d.y * 0.5).sin_cos();
    let tilt = Quat::from_xyzw(-d.z * sin, 0.0, d.x * sin, cos).normalize();
    Mat4::from_rotation_translation(tilt, EYE).inverse()
}

/// 45 degrees across, whatever the window's shape (`0x8bac80`).
fn projection(aspect: f32) -> Mat4 {
    let across = 45f32.to_radians();
    let down = 2.0 * ((across / 2.0).tan() / aspect).atan();
    directx::perspective(down, aspect, 100.0, 5000.0)
}

/// The camera above that the shadows are seen from: the usual projection from another place (`0x8efae0`).
fn shadow_view() -> Mat4 {
    look_at_mat4(Vec3::new(1.0, 1000.0, 0.0), Vec3::ZERO, Vec3::Y)
}

/// A place to stand, with whole degrees as in the client.
#[derive(Clone, Copy)]
struct Point {
    position: Vec3,
    degrees: i32,
}

impl Point {
    fn of(room: &Character, name: &str) -> Result<Self> {
        let point = room.point(name);
        let (position, q) = point.ok_or_else(|| invalid(format!("{ROOM}: tidak ada {name}")))?;
        let w = if q.y < 0.0 { -q.w } else { q.w };
        Ok(Self {
            position,
            degrees: (2.0 * w.clamp(-1.0, 1.0).acos() * DEGREES) as i32,
        })
    }
}

/// Degrees for someone at `from` to face `to`; 0 faces -z, the camera (`0x96cec0`).
fn facing(from: Vec3, to: Vec3) -> i32 {
    let turn = |a: f32| if a < 0.0 { a + 6.283_185_5 } else { a };
    let d = to - from;
    (turn(4.712_389 - turn(d.z.atan2(d.x))) * DEGREES) as i32
}

fn rotation(degrees: i32) -> Quat {
    Quat::from_rotation_y((degrees as f32).to_radians())
}

struct Slot {
    character: Character,
    drawables: Vec<Drawable>,
    /// None: nobody, just the figure of an empty slot.
    motions: Option<Motions>,
    home: Point,
    position: Vec3,
    degrees: i32,
    /// Follows `degrees`.
    rotation: Quat,
}

impl Slot {
    fn root(&self) -> Mat4 {
        Mat4::from_rotation_translation(self.rotation, self.position)
    }

    /// `selected` is what the selected character does, None for the others.
    fn update(&mut self, dt: f32, selected: Option<Pose>, stand: Point) {
        let turned = self
            .rotation
            .slerp(rotation(self.degrees), (4.0 * dt).min(1.0));
        self.rotation = turned.normalize();
        let Some(motions) = self.motions else {
            let [chosen, other] = EMPTY_MOTIONS;
            self.character
                .play(if selected.is_some() { chosen } else { other }, 300.0);
            return;
        };
        if !matches!(selected, Some(Pose::Free) | None) {
            // `0x6734b0` keeps x and z.
            self.position.y = stand.position.y;
        }
        let fade = |motion| self.character.usual_fade(motion);
        match selected {
            Some(Pose::Stand) => {
                let fade = fade(motions.idle);
                return self.character.play(motions.idle, fade);
            }
            Some(Pose::Confirm) => {
                let fade = fade(motions.confirm);
                return self.character.play_once(motions.confirm, fade);
            }
            Some(Pose::Delete) => return self.character.play(motions.delete, 200.0),
            Some(Pose::Free) | None => {}
        }
        let target = match selected {
            Some(_) => stand,
            None => self.home,
        };
        if self.position == target.position {
            self.degrees = target.degrees;
            self.character.play(motions.idle, 200.0);
            return;
        }
        self.character.play(motions.walk, 200.0);
        let way = target.position - self.position;
        let step = way.normalize() * dt * WALK_SPEED;
        if step.length() < way.length() {
            self.position += step;
            self.degrees = facing(self.position, target.position);
        } else {
            self.position = target.position;
        }
    }

    /// Whether the line from `eye` along `direction` meets one of the boxes.
    fn hit(&self, eye: Vec3, direction: Vec3) -> bool {
        let inside = self.root().inverse();
        let (eye, direction) = (
            inside.transform_point3(eye),
            inside.transform_vector3(direction),
        );
        self.character.boxes.iter().any(|b| {
            let along = |v: Vec3| Vec3::from(b.axes.map(|axis| v.dot(axis.into())));
            let (from, way) = (along(eye - Vec3::from(b.center)), along(direction));
            let half = Vec3::from(b.size) / 2.0;
            let (a, b) = ((-half - from) / way, (half - from) / way);
            let (enter, leave) = (a.min(b).max_element(), a.max(b).min_element());
            enter >= 0.0 && enter <= leave
        })
    }
}

pub struct SelectScreen {
    room_drawables: Vec<Drawable>,
    /// None where the character could not be loaded.
    slots: [Option<Slot>; SLOTS],
    /// Where the selected character goes.
    stand: Point,
    /// Seconds since it was loaded.
    age: f32,
}

impl SelectScreen {
    /// `looks` are the account's characters, each with the item ids it wears; the one in slot `selected` is
    /// in front.
    pub fn load(
        wardrobe: &mut Wardrobe,
        looks: &[(login::Character, Vec<u32>)],
        selected: usize,
        renderer: &Renderer,
    ) -> Result<Self> {
        let room = wardrobe.room(ROOM)?;
        let stand = Point::of(&room, "stand_point")?;
        let mut slots = [const { None }; SLOTS];
        for (i, slot) in slots.iter_mut().enumerate() {
            let look = looks.iter().find(|(look, _)| look.slot == i);
            let loaded = match look {
                Some((look, worn)) => wardrobe
                    .dress(look, worn)
                    .map(|(character, motions)| (character, Some(motions))),
                None => wardrobe.empty_slot(&EMPTY_MOTIONS).map(|c| (c, None)),
            };
            let (mut character, motions) = match loaded {
                Ok(loaded) => loaded,
                Err(e) => {
                    eprintln!("Slot {i} tidak bisa digambar: {e}");
                    continue;
                }
            };
            let home = match motions {
                Some(_) => Point::of(&room, &format!("s{i:02}"))?,
                None => Point::of(&room, &format!("t{i:02}"))?,
            };
            let start = if i == selected && motions.is_some() {
                stand
            } else {
                home
            };
            if character.boxes.is_empty() {
                // `0x8fb1b0`; Titania float.
                let titania = look.is_some_and(|(look, _)| look.race == 1);
                character.boxes.push(HitBox {
                    center: [0.0, if titania { 90.0 } else { 70.0 }, 0.0],
                    size: [70.0, 140.0, 70.0],
                    axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                });
            }
            *slot = Some(Slot {
                drawables: character.upload(renderer),
                character,
                motions,
                home,
                position: start.position,
                degrees: start.degrees,
                rotation: rotation(start.degrees),
            });
        }
        let room_drawables = room.upload(renderer);
        room.place(renderer, &room_drawables, Mat4::IDENTITY);
        let mut screen = Self {
            room_drawables,
            slots,
            stand,
            age: 0.0,
        };
        // Starts the motions.
        screen.update(0.0, selected, Pose::Free);
        Ok(screen)
    }

    /// Gives the sounds that the characters make. They stand so near that they are as loud as any other (`0x900ae0`).
    pub fn update(&mut self, dt: f32, selected: usize, pose: Pose) -> Vec<u32> {
        self.age += dt;
        let mut sounds = Vec::new();
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if let Some(slot) = slot {
                sounds.extend(slot.character.advance(dt));
                slot.update(dt, (i == selected).then_some(pose), self.stand);
            }
        }
        sounds
    }

    /// Whether the character has shown that it was chosen.
    pub fn confirmed(&self, slot: usize) -> bool {
        let slot = self.slots.get(slot).and_then(Option::as_ref);
        let motion = slot.and_then(|s| Some((s, s.motions?.confirm)));
        motion.is_none_or(|(s, motion)| s.character.ended(motion))
    }

    /// The nearest character under the cursor; `x` and `y` go from 0 to 1, from the top left.
    pub fn pick(&self, x: f32, y: f32, aspect: f32) -> Option<usize> {
        let lens = projection(aspect);
        let ahead = Vec3::new(
            (x * 2.0 - 1.0) / lens.x_axis.x,
            (1.0 - y * 2.0) / lens.y_axis.y,
            1.0,
        );
        let direction = view().inverse().transform_vector3(ahead.normalize());
        let slots = self.slots.iter().enumerate();
        let hits = slots.filter_map(|(i, s)| Some((i, s.as_ref()?)));
        let hits = hits.filter(|(_, s)| s.hit(EYE, direction));
        let distance = |s: &Slot| s.position.distance(EYE);
        let nearest = hits.min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)));
        nearest.map(|(i, _)| i)
    }

    pub fn draw(&self, renderer: &Renderer, target: &wgpu::Texture) {
        let seen = self.age >= UNSEEN;
        let slots = || self.slots.iter().flatten().filter(|_| seen);
        for s in slots() {
            s.character.place(renderer, &s.drawables, s.root());
        }
        let feet: Vec<Vec3> = slots().map(|s| s.position).collect();
        let lens = projection(target.width() as f32 / target.height() as f32);
        renderer.draw(
            target,
            lens * view(),
            lens * shadow_view(),
            &self.room_drawables,
            slots().flat_map(|s| &s.drawables),
            &feet,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a point is in a window of 1024x768, traced by hand from the client's matrices.
    #[test]
    fn camera_matches_the_traced_positions() {
        let camera = projection(4.0 / 3.0) * view();
        for (point, x, y) in [
            (Vec3::new(0.0, -1.834_091_2, -208.835_37), 512.0, 545.7),
            (
                Vec3::new(-106.424_126, 2.436_996_5, 121.443_73),
                345.5,
                345.6,
            ),
            (Vec3::new(188.528_67, 2.436_996_5, -32.074_85), 875.3, 410.2),
        ] {
            let p = camera.project_point3(point);
            let (px, py) = ((p.x + 1.0) * 512.0, (1.0 - p.y) * 384.0);
            assert!((px - x).abs() < 0.1 && (py - y).abs() < 0.1, "{px} {py}");
        }
        let p = (projection(4.0 / 3.0) * shadow_view())
            .project_point3(Vec3::new(-106.424, 0.0, 121.444));
        let (u, v) = (p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
        assert!(
            (u - 0.6466).abs() < 1e-3 && (v - 0.3287).abs() < 1e-3,
            "{u} {v}"
        );
    }

    #[test]
    fn walks_to_the_front_and_back() {
        let mut wardrobe = Wardrobe::open(std::path::Path::new("../../data")).unwrap();
        let room = wardrobe.room(ROOM).unwrap();
        let point = |name| Point::of(&room, name).unwrap();
        let (stand, home) = (point("stand_point"), point("s00"));
        for (name, degrees) in [
            ("s00", 330),
            ("s01", 15),
            ("s02", 60),
            ("s03", 290),
            ("t03", 315),
        ] {
            assert!((point(name).degrees - degrees).abs() <= 1, "{name}");
        }
        assert_eq!(stand.degrees, 0);
        let mut slot = Slot {
            character: wardrobe.empty_slot(&[]).unwrap(),
            drawables: Vec::new(),
            motions: Some(Motions {
                idle: "111",
                walk: "121",
                confirm: "137",
                delete: "134",
                keeps_weapon: false,
            }),
            home,
            position: home.position,
            degrees: home.degrees,
            rotation: rotation(home.degrees),
        };
        // The figure's own box is 86 high and 36 wide.
        let ahead = |x, y| {
            slot.hit(
                home.position + slot.rotation * Vec3::new(x, y, -300.0),
                slot.rotation * Vec3::Z,
            )
        };
        assert!(ahead(0.0, 86.0) && ahead(17.0, 1.0));
        assert!(!ahead(0.0, 87.0) && !ahead(19.0, 1.0));
        let dt = 1.0 / 60.0;
        slot.update(dt, Some(Pose::Free), stand);
        let expected = Vec3::new(-105.401_88, 2.395_971, 118.271_28);
        assert!(
            slot.position.abs_diff_eq(expected, 1e-3),
            "{}",
            slot.position
        );
        assert!((slot.degrees - 342).abs() <= 1, "{}", slot.degrees);
        let frames = |slot: &mut Slot, selected| {
            let target = if selected { stand } else { home };
            (1..).find(|_| {
                slot.update(dt, selected.then_some(Pose::Free), stand);
                slot.position == target.position
            })
        };
        assert_eq!(frames(&mut slot, true), Some(104));
        slot.update(dt, Some(Pose::Free), stand);
        assert_eq!(slot.degrees, 0);
        assert_eq!(frames(&mut slot, false), Some(105));
        // Turned by the short way: from 0 through 359 to the way back.
        for _ in 0..180 {
            slot.update(dt, None, stand);
        }
        assert!(slot.rotation.angle_between(rotation(home.degrees)) < 0.01);
    }
}
