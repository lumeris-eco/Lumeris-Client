//! Puts a player character together from the game archives and moves it.
//!
//! From eco.exe: default part names `0x8fb250`, body merge `0x8ff070`, sockets `0x9304e0` (part slot N goes to socket
//! `sNN`) and `0x52fd00` (their transform), animation names of parts `0x8ff680`, looping `0x50a420`.

use crate::net::invalid;
use eco_assets::anim::{Clip, parse_clip};
use eco_assets::archive::Archive;
use eco_assets::attr::{Material, parse_attr};
use eco_assets::mrb::{Mesh, Model, Skeleton, parse_model};
use eco_assets::tex::{Texture, parse_texture};
use eco_render::material::{Context, parse_context};
use eco_render::pose::Pose;
use eco_render::{Drawable, Renderer};
use glam::Mat4;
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
    socket: Option<&'static str>,
    skeleton: Skeleton,
    pieces: Vec<Piece>,
    clip: Option<Clip>,
    /// Milliseconds into the clip.
    time: f32,
}

pub struct Character {
    /// The body comes first.
    parts: Vec<Part>,
    /// Brightness ramp that all toon materials share.
    pub ramp: Texture,
}

/// The archives that hold characters and faces.
struct Archives {
    attr: Vec<Archive>,
    mrb: Vec<Archive>,
    tex: Vec<Archive>,
    anim: Vec<Archive>,
    ct: Archive,
}

/// Male Emil without equipment: torso and arms, shorts, thighs, lower legs. The first one's skeleton moves them all.
const BODY: [&str; 4] = [
    "00_00_00_00.txt",
    "00_01_00_00.txt",
    "00_24_00_00.txt",
    "00_25_00_00.txt",
];
const BODY_CLIP: &str = "00_00_";
/// Part, the first half of its animation names, and the socket it hangs from: face, hair.
const PARTS: [(&str, &str, &str); 2] = [
    ("00_02_00_00.txt", "00_02_00_", "s00"),
    ("00_03_00_50.txt", "00_03_00_", "s01"),
];
/// Row 0 (bare hands) of chr_act_tbl.csv.
const IDLE: u32 = 111;

impl Archives {
    fn open(data: &Path) -> Result<Self> {
        let groups: Vec<String> = ["chara".to_owned(), "face".to_owned()]
            .into_iter()
            .chain((2..=10).map(|n| format!("chara{n}")))
            .chain((2..=3).map(|n| format!("face{n}")))
            .collect();
        let open = |kind| {
            let paths = groups.iter().map(|g| data.join(g).join(kind));
            // Not every group has every kind.
            let there = paths.filter(|p| p.with_extension("hed").exists());
            there.map(|p| Archive::open(&p)).collect::<Result<Vec<_>>>()
        };
        Ok(Self {
            attr: open("attr")?,
            mrb: open("mrb")?,
            tex: open("tex")?,
            anim: open("anim")?,
            ct: Archive::open(&data.join("chara/ct"))?,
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
            let texture = need(&mut self.tex, &material.textures[0])?;
            let texture = parse_texture(&texture).ok_or_else(|| invalid("tekstur rusak"))?;
            let context = match material.context.as_slice() {
                b"" if mesh.palette.is_empty() => b"RIGID_TOON.CT",
                b"" => b"BLEND_TOON.CT",
                name => name,
            };
            let context = self.context(context)?;
            pieces.push(Piece {
                mesh,
                texture,
                material,
                context,
            });
        }
        Ok((skeleton, pieces))
    }

    fn context(&mut self, name: &[u8]) -> Result<Context> {
        let bytes = need(std::slice::from_mut(&mut self.ct), name)?;
        let name = String::from_utf8_lossy(name);
        parse_context(&bytes).ok_or_else(|| invalid(format!("material {name} belum didukung")))
    }

    /// Hair and other rigid parts have no clip.
    fn clip(&mut self, name: &str, number: u32) -> Result<Option<Clip>> {
        let name = format!("{name}{number}.MRB");
        let bytes = find(&mut self.anim, name.as_bytes())?;
        let clip = |b: Vec<u8>| parse_clip(&b).ok_or_else(|| invalid(format!("{name}: rusak")));
        bytes.map(clip).transpose()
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

/// `data` is the game's data folder.
pub fn emil_male(data: &Path) -> Result<Character> {
    let mut archives = Archives::open(data)?;
    let (skeleton, mut pieces) = archives.load(BODY[0])?;
    for name in &BODY[1..] {
        pieces.append(&mut archives.load(name)?.1);
    }
    let mut parts = vec![Part {
        socket: None,
        skeleton,
        pieces,
        clip: archives.clip(BODY_CLIP, IDLE)?,
        time: 0.0,
    }];
    for (name, clip, socket) in PARTS {
        let (skeleton, pieces) = archives.load(name)?;
        parts.push(Part {
            socket: Some(socket),
            skeleton,
            pieces,
            clip: archives.clip(clip, IDLE)?,
            time: 0.0,
        });
    }
    let ramp = need(&mut [Archive::open(&data.join("other/tex"))?], b"toon.bmp")?;
    let ramp = parse_texture(&ramp).ok_or_else(|| invalid("toon.bmp: rusak"))?;
    Ok(Character { parts, ramp })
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
            let at = part.socket.map_or(Some(root), |name| {
                body_pose.socket(&body.skeleton, name.as_bytes())
            });
            // A part whose socket is missing stays at the root.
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
    fn clips_loop_like_the_client() {
        assert_eq!(advance(900.0, 0.1, 1000.0), 1000.0); // exactly the end still shows the last key
        assert!((advance(900.0, 0.15, 1000.0) - 50.0).abs() < 1e-3);
        assert!((advance(0.0, 3.25, 1000.0) - 250.0).abs() < 1e-3);
        assert_eq!(advance(0.0, 0.5, 0.0), 500.0);
    }
}
