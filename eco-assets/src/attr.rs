//! `attr` entries (named `.txt`, but binary): which model to load and the material of each of its meshes.
//! Ported from the loader at `0x938230`. That loader also reads versions 2 and 3 and a text form; the game data only
//! has version 4, so only that is ported.

use crate::mrb::Name;

pub struct Attr {
    /// File name of the model.
    pub model: Name,
    /// Number of the effect that goes with the model, 0 for none.
    pub effect: u16,
    pub materials: Vec<Material>,
}

#[derive(Clone)]
pub struct Material {
    /// Name of the mesh this belongs to. It may be missing from the model; the client then skips the record.
    pub node: Name,
    /// Render state file (`.CT`), empty for the default.
    pub context: Name,
    /// File names, empty where unused.
    pub textures: [Name; 4],
    /// Name of the part of the effect that moves the textures (`0x9a25e0`).
    pub movement: Name,
    pub diffuse: [f32; 4],
    pub ambient: [f32; 4],
    pub specular: [f32; 4],
    pub emissive: [f32; 4],
    pub power: f32,
    pub visible: bool,
}

const HEADER: usize = 18;
const RECORD: usize = 125;

pub fn parse_attr(bytes: &[u8]) -> Option<Attr> {
    let u32_at = |at: usize| Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?));
    // Strings are stored as offsets from the start of the entry.
    let text = |at: usize| {
        let rest = bytes.get(u32_at(at)? as usize..)?;
        Some(rest[..rest.iter().position(|&b| b == 0)?].to_vec())
    };
    if u32_at(0)? != 4 {
        return None;
    }
    let records = bytes.get(HEADER..)?.len() / RECORD;
    let count = u32_at(12)? as usize;
    if count > records {
        return None;
    }
    let materials = (0..count)
        .map(|i| {
            let r = HEADER + i * RECORD;
            let float = |at: usize| u32_at(r + at).map(f32::from_bits);
            let color =
                |at: usize| Some([float(at)?, float(at + 4)?, float(at + 8)?, float(at + 12)?]);
            Some(Material {
                node: text(r)?,
                context: text(r + 4)?,
                textures: [text(r + 8)?, text(r + 12)?, text(r + 16)?, text(r + 20)?],
                movement: text(r + 24)?,
                diffuse: color(56)?,
                ambient: color(72)?,
                specular: color(88)?,
                emissive: color(104)?,
                power: float(120)?,
                visible: *bytes.get(r + 124)? != 0,
            })
        })
        .collect::<Option<_>>()?;
    Some(Attr {
        model: text(8)?,
        effect: u16::from_le_bytes(*bytes.get(16..)?.first_chunk()?),
        materials,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::open;

    #[test]
    fn water_moves() {
        let bytes = open("mapobj/attr").read("26_funsui01.txt");
        let fountain = parse_attr(&bytes.unwrap().unwrap()).unwrap();
        let moving = fountain.materials.iter().map(|m| &m.movement[..]);
        assert_eq!(fountain.effect, 9301);
        assert!(moving.into_iter().any(|m| m == b"V-[060f]"));
    }

    #[test]
    fn emil_torso_material() {
        let bytes = open("chara/attr").read("00_00_00_00.txt").unwrap().unwrap();
        let a = parse_attr(&bytes).unwrap();
        assert_eq!(
            (a.model.as_slice(), a.materials.len()),
            (&b"00_00_00.MRB"[..], 1)
        );
        let m = &a.materials[0];
        assert_eq!(m.node, b"00_00_00");
        assert_eq!(m.textures[0], b"00_00_00_00.tga");
        assert_eq!(
            (m.diffuse, m.ambient),
            ([0.5, 0.5, 0.5, 1.0], [0.25, 0.25, 0.25, 0.0])
        );
        assert!(m.context.is_empty() && m.visible);
        for n in 0..bytes.len() {
            let _ = parse_attr(&bytes[..n]); // no panic
        }
    }
}
