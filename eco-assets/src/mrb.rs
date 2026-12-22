//! `MRB`: models (`*/mrb`) and animations (`*/anim`) in one block container.
//!
//! Ported from eco.exe: container `0x532a20`, model loader `0x5203d0`, skeleton `0x51fad0`, mesh `0x51f2c0` with its
//! vertex build `0x51e780`/`0x51ea10` and weights `0x51e340`/`0x51e4a0`, boxes `0x51fe00`. Animation blocks: [`crate::anim`].

use std::collections::HashMap;

/// Names are raw bytes: some are Shift-JIS, and the client compares them byte by byte.
pub type Name = Vec<u8>;

const MESH: u32 = 1;
const SKELETON: u32 = 2;
const BOXES: u32 = 4;
/// "No bone" in the skeleton and in the skin.
const NONE: u8 = 255;

/// One array of a block: `count * stride` bytes.
#[derive(Clone, Copy)]
pub(crate) struct Slot<'a> {
    pub count: usize,
    pub stride: usize,
    pub data: &'a [u8],
}

pub(crate) struct Block<'a> {
    pub kind: u32,
    pub name: &'a [u8],
    pub slots: [Option<Slot<'a>>; 32],
}

pub struct Model {
    pub skeleton: Skeleton,
    pub meshes: Vec<Mesh>,
    /// What a click has to hit. Most models have none.
    pub boxes: Vec<HitBox>,
}

pub struct HitBox {
    pub center: [f32; 3],
    /// Along each of `axes`.
    pub size: [f32; 3],
    pub axes: [[f32; 3]; 3],
}

#[derive(Default)]
pub struct Skeleton {
    /// Parents come before their children.
    pub bones: Vec<Bone>,
}

pub struct Bone {
    pub name: Name,
    /// A socket is where another model attaches. Its transform is relative to its parent; a real bone's is the bind
    /// pose in model space.
    pub socket: bool,
    pub parent: Option<usize>,
    pub position: [f32; 3],
    /// Quaternion x, y, z, w.
    pub rotation: [f32; 4],
    /// Can be negative (mirrored bones).
    pub scale: [f32; 3],
}

/// One draw with one material. Left-handed, +Y up, facing -Z, front faces clockwise.
pub struct Mesh {
    /// `Material::node` in the attr entry refers to this.
    pub name: Name,
    pub vertices: Vec<Vertex>,
    /// Three per triangle.
    pub indices: Vec<u32>,
    /// Bone names that `Vertex::bones` indexes. Empty when the mesh is rigid.
    pub palette: Vec<Name>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// v = 0 is the first texture row.
    pub uv: [f32; 2],
    /// Blue, green, red, alpha.
    pub color: [u8; 4],
    /// The client blends three bones, the strongest first; the weights add up to 1.
    pub weights: [f32; 3],
    pub bones: [u8; 3],
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*b.get(at..)?.first_chunk()?))
}

pub(crate) fn f32s<const N: usize>(b: &[u8]) -> [f32; N] {
    std::array::from_fn(|i| f32::from_le_bytes(std::array::from_fn(|j| b[i * 4 + j])))
}

pub(crate) fn until_nul(b: &[u8]) -> &[u8] {
    b.split(|&c| c == 0).next().unwrap_or_default()
}

impl<'a> Slot<'a> {
    /// Row `i`, if the slot has rows of exactly `stride` bytes and enough of them.
    pub fn row(&self, i: usize, stride: usize) -> Option<&'a [u8]> {
        if self.stride != stride || i >= self.count {
            return None;
        }
        Some(&self.data[i * stride..][..stride])
    }
}

/// NUL-separated names up to the first empty one (`0x502f90`).
pub(crate) fn names(slot: Slot) -> Vec<Name> {
    let each = slot.data.split(|&c| c == 0);
    each.take_while(|n| !n.is_empty()).map(Name::from).collect()
}

/// None if the container is malformed. The size field of each block has to agree with its slots.
pub(crate) fn blocks(bytes: &[u8]) -> Option<Vec<Block<'_>>> {
    if !bytes.starts_with(b"MRB\0") {
        return None;
    }
    let mut at = 12;
    let mut out = Vec::new();
    for _ in 0..u32_at(bytes, 8)? {
        let start = at;
        let kind = u32_at(bytes, at)?;
        let name = until_nul(bytes.get(at + 4..at + 36)?);
        let size = u32_at(bytes, at + 36)? as usize;
        let flags = u32_at(bytes, at + 40)?;
        at += 44;
        let mut slots = [None; 32];
        for (bit, slot) in slots.iter_mut().enumerate() {
            if flags >> bit & 1 == 0 {
                continue;
            }
            let count = u32_at(bytes, at)? as usize;
            let stride = u32_at(bytes, at + 4)? as usize;
            let len = count.checked_mul(stride)?;
            let data = bytes.get(at + 8..)?.get(..len)?;
            *slot = Some(Slot {
                count,
                stride,
                data,
            });
            at += 8 + len.next_multiple_of(4);
        }
        if at - start != size {
            return None;
        }
        out.push(Block { kind, name, slots });
    }
    (at == bytes.len()).then_some(out)
}

/// None if this is not a well-formed model. A file without a skeleton gives an empty one.
pub fn parse_model(bytes: &[u8]) -> Option<Model> {
    let blocks = blocks(bytes)?;
    // The client loads the first skeleton before anything else and ignores type 0 blocks.
    let skeleton = match blocks.iter().find(|b| b.kind == SKELETON) {
        Some(b) => parse_skeleton(b)?,
        None => Skeleton::default(),
    };
    let mut meshes = Vec::new();
    for b in blocks.iter().filter(|b| b.kind == MESH) {
        // The client skips a mesh without positions or triangles.
        if let (Some(positions), Some(triangles)) = (b.slots[0], b.slots[1]) {
            meshes.push(parse_mesh(b, positions, triangles)?);
        }
    }
    let boxes = blocks.iter().filter(|b| b.kind == BOXES);
    let boxes = boxes.filter_map(|b| b.slots[1]).flat_map(|s| {
        (0..s.count).filter_map(move |i| {
            let r = s.row(i, 60)?;
            Some(HitBox {
                center: f32s(r),
                size: f32s(&r[12..]),
                axes: [24, 36, 48].map(|at| f32s(&r[at..])),
            })
        })
    });
    Some(Model {
        skeleton,
        meshes,
        boxes: boxes.collect(),
    })
}

fn parse_skeleton(b: &Block) -> Option<Skeleton> {
    let (names, records) = (b.slots[0]?, b.slots[1]?);
    let mut names = names.data.split(|&c| c == 0);
    let bones = (0..records.count)
        .map(|i| {
            let r = records.row(i, 48)?;
            let parent = (r[5] != NONE).then_some(r[5] as usize);
            if parent.is_some_and(|p| p >= i) {
                return None;
            }
            Some(Bone {
                name: names.next()?.to_vec(),
                socket: r[0] & 1 == 1,
                parent,
                position: f32s(&r[8..]),
                rotation: f32s(&r[20..]),
                scale: f32s(&r[36..]),
            })
        })
        .collect::<Option<_>>()?;
    Some(Skeleton { bones })
}

/// The file indexes each attribute separately; the client welds equal combinations into one vertex.
fn parse_mesh(b: &Block, positions: Slot, triangles: Slot) -> Option<Mesh> {
    // Attribute slot and its index slot. Without both, the attribute keeps its default.
    let pair = |data: usize, index: usize| b.slots[data].zip(b.slots[index]);
    let (normals, uvs) = (pair(2, 3), pair(4, 5));
    let (colors, alphas) = (pair(6, 7), pair(11, 12));
    let skin = b.slots[9].zip(b.slots[10]);
    let corner = |indices: Slot, triangle: usize, corner: usize| {
        let r = indices.row(triangle, 6)?;
        Some(u16::from_le_bytes([r[corner * 2], r[corner * 2 + 1]]) as usize)
    };
    let optional = |p: Option<(Slot, Slot)>, t, c| match p {
        Some((_, indices)) => corner(indices, t, c),
        None => Some(0),
    };

    let mut welded = HashMap::new();
    let mut vertices = Vec::new();
    let mut indices = Vec::with_capacity(triangles.count.checked_mul(3)?);
    for t in 0..triangles.count {
        for c in 0..3 {
            let position = corner(triangles, t, c)?;
            let (n, uv) = (optional(normals, t, c)?, optional(uvs, t, c)?);
            let (color, alpha) = (optional(colors, t, c)?, optional(alphas, t, c)?);
            let key = (position, n, uv, color, alpha);
            if let Some(&i) = welded.get(&key) {
                indices.push(i);
                continue;
            }
            let mut v = Vertex {
                position: f32s(positions.row(position, 12)?),
                normal: match normals {
                    Some((s, _)) => f32s(s.row(n, 12)?),
                    None => [0.0; 3],
                },
                uv: match uvs {
                    Some((s, _)) => f32s(s.row(uv, 8)?),
                    None => [0.0; 2],
                },
                color: match colors {
                    Some((s, _)) => *s.row(color, 4)?.first_chunk()?,
                    None => [255; 4],
                },
                weights: [1.0, 0.0, 0.0],
                bones: [0; 3],
            };
            if let Some((s, _)) = alphas {
                v.color[3] = s.row(alpha, 1)?[0];
            }
            if let Some((_, s)) = skin {
                (v.weights, v.bones) = influences(s.row(position, 20)?);
            }
            let i = vertices.len() as u32;
            welded.insert(key, i);
            vertices.push(v);
            indices.push(i);
        }
    }
    let palette = skin.map_or(Vec::new(), |(palette, _)| names(palette));
    Some(Mesh {
        name: b.name.to_vec(),
        vertices,
        indices,
        palette,
    })
}

/// `f32 weight[4], u8 bone[4]`. As in the client: the fourth weight is what the others leave, the strongest three
/// bones count, and the third takes the rest. A vertex without bones follows the first one.
fn influences(row: &[u8]) -> ([f32; 3], [u8; 3]) {
    let mut w: [f32; 4] = f32s(row);
    w[3] = 1.0 - (w[0] + w[1] + w[2]);
    let mut pairs: [(f32, u8); 4] = std::array::from_fn(|i| match row[16 + i] {
        NONE => (0.0, 0),
        bone => (w[i], bone),
    });
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
    if row[16..20] == [NONE; 4] {
        pairs[0].0 = 1.0;
    }
    let (first, second) = (pairs[0].0, pairs[1].0);
    (
        [first, second, 1.0 - first - second],
        [pairs[0].1, pairs[1].1, pairs[2].1],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::open;

    #[test]
    fn emil_torso() {
        let bytes = open("chara/mrb").read("00_00_00.mrb").unwrap().unwrap();
        let m = parse_model(&bytes).unwrap();
        assert_eq!(m.skeleton.bones.len(), 108);
        let head = m.skeleton.bones.iter().find(|b| b.name == b"Bip01 Head");
        assert!((head.unwrap().position[1] - 115.4).abs() < 0.1);
        let [mesh] = &m.meshes[..] else {
            panic!("one mesh expected")
        };
        assert_eq!(
            (mesh.name.as_slice(), mesh.indices.len()),
            (&b"00_00_00"[..], 782 * 3)
        );
        let is_bone = |n: &Name| m.skeleton.bones.iter().any(|b| !b.socket && b.name == *n);
        assert!(!mesh.palette.is_empty() && mesh.palette.iter().all(is_bone));
        for v in &mesh.vertices {
            assert!((v.weights.iter().sum::<f32>() - 1.0).abs() < 1e-5);
            assert!(v.bones.iter().all(|&b| (b as usize) < mesh.palette.len()));
        }
        // Cutting the file anywhere is an error, never a panic.
        for n in (0..bytes.len()).step_by(97) {
            assert!(parse_model(&bytes[..n]).is_none());
        }
    }

    #[test]
    fn influences_follow_the_client() {
        let row = |w: [f32; 4], b: [u8; 4]| {
            let w = w.iter().flat_map(|w| w.to_le_bytes());
            w.chain(b).collect::<Vec<u8>>()
        };
        let (w, b) = influences(&row([0.125, 0.5, 0.25, 9.0], [1, 2, 3, 4]));
        assert_eq!((w, b), ([0.5, 0.25, 0.25], [2, 3, 1]));
        let none = influences(&row([0.0; 4], [255; 4]));
        assert_eq!(none, ([1.0, 0.0, 0.0], [0; 3]));
    }
}
