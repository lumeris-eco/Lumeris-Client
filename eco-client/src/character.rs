//! Puts a player character together from the game archives and moves it.
//!
//! From eco.exe: default part names `0x8fb250`, body merge `0x8ff070`, sockets `0x9304e0` (part slot N goes to socket
//! `sNN`) and `0x52fd00` (their transform), animation names of parts `0x8ff680`, looping `0x50a420`.

use crate::look::{self, Tables};
use crate::net::invalid;
use eco_assets::anim::{Clip, parse_clip};
use eco_assets::archive::Archive;
use eco_assets::attr::{Material, parse_attr};
use eco_assets::mrb::{Mesh, Model, Name, Skeleton, parse_model};
use eco_assets::tex::{Texture, parse_texture};
use eco_protocol::login;
use eco_render::material::{Context, parse_context};
use eco_render::pose::Pose;
use eco_render::{Drawable, Renderer};
use glam::{Mat4, Vec3};
use std::io::Result;
use std::path::Path;

struct Piece {
    mesh: Mesh,
    texture: Texture,
    material: Material,
    context: Context,
}

/// A model with its own skeleton and animation.
struct Part {
    /// Where on the body it hangs; None for the body itself.
    socket: Option<String>,
    skeleton: Skeleton,
    pieces: Vec<Piece>,
    clip: Option<Clip>,
    /// Milliseconds into the clip.
    time: f32,
    scale: f32,
}

pub struct Character {
    /// The body comes first.
    parts: Vec<Part>,
}

/// The archives that hold characters and faces.
struct Archives {
    attr: Vec<Archive>,
    mrb: Vec<Archive>,
    tex: Vec<Archive>,
    anim: Vec<Archive>,
    ct: Vec<Archive>,
}

/// Folders with characters or their equipment. The client puts the files of all of them in one map (`0x936d80`), where a
/// later folder replaces a name of an earlier one.
const FOLDERS: [&str; 19] = [
    "chara",
    "chara2",
    "chara3",
    "chara4",
    "chara5",
    "chara6",
    "chara7",
    "chara8",
    "chara9",
    "chara10",
    "face",
    "face2",
    "face3",
    "effect",
    "monster",
    "monster2",
    "npc",
    "marionette",
    "other",
];

impl Archives {
    fn open(data: &Path) -> Result<Self> {
        let open = |kind| {
            // The first hit counts in `find`, so the last folder comes first.
            let paths = FOLDERS.iter().rev().map(|f| data.join(f).join(kind));
            // Not every folder has every kind.
            let there = paths.filter(|p| p.with_extension("hed").exists());
            there.map(|p| Archive::open(&p)).collect::<Result<Vec<_>>>()
        };
        Ok(Self {
            attr: open("attr")?,
            mrb: open("mrb")?,
            tex: open("tex")?,
            anim: open("anim")?,
            ct: open("ct")?,
        })
    }

    /// The model an attr entry names, and its visible meshes.
    fn load(&mut self, attr: &str) -> Result<(Skeleton, Vec<Piece>)> {
        let materials = need(&mut self.attr, attr.as_bytes())?;
        let attr = parse_attr(&materials).ok_or_else(|| invalid(format!("{attr}: rusak")))?;
        let model = need(&mut self.mrb, &attr.model)?;
        let Model { skeleton, meshes } =
            parse_model(&model).ok_or_else(|| invalid("model rusak"))?;
        let mut materials = attr.materials;
        let mut pieces = Vec::new();
        for mesh in meshes {
            let Some(i) = materials.iter().position(|m| m.node == mesh.name) else {
                continue;
            };
            let material = materials.swap_remove(i);
            if !material.visible {
                continue;
            }
            match self.piece(mesh, material) {
                Ok(piece) => pieces.push(piece),
                Err(e) => eprintln!("Sebagian model tidak digambar: {e}"),
            }
        }
        Ok((skeleton, pieces))
    }

    fn piece(&mut self, mesh: Mesh, material: Material) -> Result<Piece> {
        let texture = need(&mut self.tex, &material.textures[0])?;
        let texture = parse_texture(&texture).ok_or_else(|| invalid("tekstur rusak"))?;
        let context = match material.context.as_slice() {
            b"" if mesh.palette.is_empty() => b"RIGID_TOON.CT",
            b"" => b"BLEND_TOON.CT",
            name => name,
        };
        let bytes = need(&mut self.ct, context)?;
        let name = String::from_utf8_lossy(context);
        let context = parse_context(&bytes)
            .ok_or_else(|| invalid(format!("material {name} belum didukung")))?;
        Ok(Piece {
            mesh,
            texture,
            material,
            context,
        })
    }

    /// The first of `names` that loads.
    fn first(&mut self, names: &[String]) -> Result<(Skeleton, Vec<Piece>)> {
        let mut result = Err(invalid("tidak ada nama model"));
        for name in names {
            result = self.load(name);
            if result.is_ok() {
                break;
            }
        }
        result
    }

    /// Meshes of a body piece that the bones of `body` can move. If one does not fit, the client also adds what fits
    /// from the next name (`0x8f8ef0`).
    fn body_piece(&mut self, names: &[String], body: &Skeleton) -> Result<Vec<Piece>> {
        let fits = |piece: &Piece| {
            let has = |bone: &Name| body.bones.iter().any(|b| !b.socket && b.name == *bone);
            piece.mesh.palette.iter().all(has)
        };
        let mut fitting = Vec::new();
        let mut error = invalid("tidak ada nama model");
        for name in names {
            match self.load(name) {
                Ok((_, pieces)) => {
                    let count = pieces.len();
                    let before = fitting.len();
                    fitting.extend(pieces.into_iter().filter(fits));
                    if fitting.len() - before == count {
                        return Ok(fitting);
                    }
                    error = invalid(format!("{name}: tulangnya tidak ada di badan"));
                }
                Err(e) => error = e,
            }
        }
        match fitting.is_empty() {
            true => Err(error),
            false => Ok(fitting),
        }
    }

    /// The first of `names` that can be read. Hair and most equipment have none.
    fn clip(&mut self, names: &[String]) -> Option<Clip> {
        names.iter().find_map(|name| {
            let bytes = find(&mut self.anim, format!("{name}.MRB").as_bytes());
            let bytes = bytes.inspect_err(|e| eprintln!("Animasi {name} dilewati: {e}"));
            parse_clip(&bytes.ok()??)
        })
    }
}

fn find(archives: &mut [Archive], name: &[u8]) -> Result<Option<Vec<u8>>> {
    for a in archives {
        if let Some(bytes) = a.read(name)? {
            return Ok(Some(bytes));
        }
    }
    Ok(None)
}

fn need(archives: &mut [Archive], name: &[u8]) -> Result<Vec<u8>> {
    let missing = || {
        let name = String::from_utf8_lossy(name);
        invalid(format!("{name} tidak ada di arsip"))
    };
    find(archives, name)?.ok_or_else(missing)
}

/// Time after `dt` seconds in a looping clip that ends at `end`.
fn advance(time: f32, dt: f32, end: f32) -> f32 {
    let time = time + dt * 1000.0;
    if time > end && end > 0.0 {
        time - (time / end).trunc() * end
    } else {
        time
    }
}

/// Everything from the game's data folder that characters are made of.
pub struct Wardrobe {
    archives: Archives,
    tables: Tables,
}

impl Wardrobe {
    pub fn open(data: &Path) -> Result<Self> {
        Ok(Self {
            archives: Archives::open(data)?,
            tables: Tables::open(data)?,
        })
    }

    /// Brightness ramp that all toon materials share.
    pub fn ramp(&mut self) -> Result<Texture> {
        let ramp = need(&mut self.archives.tex, b"toon.bmp")?;
        parse_texture(&ramp).ok_or_else(|| invalid("toon.bmp: rusak"))
    }

    /// `worn` are item ids in the order of packet 0x0029. Fails only without a body: other parts that cannot be loaded
    /// are left out, as in the client.
    pub fn dress(&mut self, look: &login::Character, worn: &[u32]) -> Result<Character> {
        let Self { archives, tables } = self;
        let names = tables.parts(look, worn);
        let motion = tables.idle(look, worn, &names);
        let (upper, others) = names.body.split_first().expect("fixed size");
        let (skeleton, mut pieces) = archives.first(&look::body_files(look, upper))?;
        for name in others.iter().filter(|n| !n.is_empty()) {
            match archives.body_piece(&look::body_files(look, name), &skeleton) {
                Ok(more) => pieces.extend(more),
                Err(e) => eprintln!("Bagian badan {name} dilewati: {e}"),
            }
        }
        let mut parts = vec![Part {
            socket: None,
            skeleton,
            pieces,
            clip: archives.clip(&tables.body_clips(look, &names, motion)),
            time: 0.0,
            scale: 1.0,
        }];
        for (slot, name) in names.slots.iter().enumerate() {
            let socket = format!("s{slot:02}");
            let mut bones = parts[0].skeleton.bones.iter();
            let there = bones.any(|b| b.socket && b.name == socket.as_bytes());
            if name.is_empty() || !there {
                continue;
            }
            match archives.first(&look::slot_files(look, name)) {
                Ok((skeleton, pieces)) => parts.push(Part {
                    socket: Some(socket),
                    skeleton,
                    pieces,
                    clip: archives.clip(&tables.slot_clips(look, &names, name, motion)),
                    time: 0.0,
                    scale: scale(look, slot),
                }),
                Err(e) => eprintln!("Bagian {name} dilewati: {e}"),
            }
        }
        Ok(Character { parts })
    }
}

/// Hats and hair ornaments get smaller on hair that lies flat, `0x8f8cb0`.
fn scale(look: &login::Character, slot: usize) -> f32 {
    let (hat, ornament) = match (look.hair_style, look.gender) {
        (7 | 11, 0) | (14, 1) => (0.96, 0.9),
        (22, 1) => (0.98, 0.95),
        (39 | 40, 1) => (0.99, 0.97),
        (52, _) => (1.0, 1.1),
        _ => (1.0, 1.0),
    };
    match slot {
        2 => hat,
        3 => ornament,
        _ => 1.0,
    }
}

impl Character {
    /// One drawable per mesh, in the order [`Self::place`] expects.
    pub fn upload(&self, renderer: &Renderer) -> Vec<Drawable> {
        let pieces = self.parts.iter().flat_map(|p| &p.pieces);
        pieces
            .map(|p| renderer.upload(&p.mesh, &p.texture, &p.material, &p.context))
            .collect()
    }

    /// Moves the animation on by `dt` seconds.
    pub fn advance(&mut self, dt: f32) {
        for p in &mut self.parts {
            if let Some(clip) = &p.clip {
                p.time = advance(p.time, dt, clip.end());
            }
        }
    }

    /// Puts the character at `root` in its current pose.
    pub fn place(&self, renderer: &Renderer, drawables: &[Drawable], root: Mat4) {
        let body = &self.parts[0];
        let pose =
            |p: &Part, root| Pose::new(&p.skeleton, p.clip.as_ref().map(|c| (c, p.time)), root);
        let body_pose = pose(body, root);
        let mut drawables = drawables.iter();
        for part in &self.parts {
            let at = part.socket.as_ref().and_then(|name| {
                let at = body_pose.socket(&body.skeleton, name.as_bytes())?;
                Some(at * Mat4::from_scale(Vec3::splat(part.scale)))
            });
            let pose = pose(part, at.unwrap_or(root));
            for (piece, drawable) in part.pieces.iter().zip(&mut drawables) {
                renderer.set_bones(drawable, &pose.palette(&part.skeleton, &piece.mesh));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn piece_keeps_the_meshes_that_fit() {
        let mut wardrobe = Wardrobe::open(Path::new("../../data")).unwrap();
        // Legs of a machine body on a human one: one of the two meshes has bones that are not there.
        let (body, _) = wardrobe.archives.load("06_00_00_00.TXT").unwrap();
        let legs = ["00_33_33_00.TXT".to_owned()];
        assert_eq!(wardrobe.archives.load(&legs[0]).unwrap().1.len(), 2);
        let fitting = wardrobe.archives.body_piece(&legs, &body).unwrap();
        assert_eq!(
            (fitting.len(), &*fitting[0].mesh.name),
            (1, &b"00_33_33"[..])
        );
        assert!(
            wardrobe
                .archives
                .body_piece(&["none.TXT".into()], &body)
                .is_err()
        );
    }

    #[test]
    fn clips_loop_like_the_client() {
        assert_eq!(advance(900.0, 0.1, 1000.0), 1000.0); // exactly the end still shows the last key
        assert!((advance(900.0, 0.15, 1000.0) - 50.0).abs() < 1e-3);
        assert!((advance(0.0, 3.25, 1000.0) - 250.0).abs() < 1e-3);
        assert_eq!(advance(0.0, 0.5, 0.0), 500.0);
    }
}
