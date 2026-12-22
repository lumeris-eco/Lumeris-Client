//! What a `.CT` file and an attr material mean for drawing. Supported are files whose vertex shader is one of the
//! client's four toon shaders, or the one for rooms and maps.

use eco_assets::attr;
use eco_assets::props::parse_props;

/// The client's one light, `0x8bc110`: direction it travels (map id 0, which the character screens use), colour, and
/// the ambient render state 0xff4c4c4c.
const LIGHT_DIRECTION: [f32; 3] = [0.408_248, -0.408_248, 0.816_497];
const LIGHT_DIFFUSE: f32 = 0.65;
const AMBIENT: f32 = 76.0 / 255.0;
/// Outline width: `thickness * 0.003` (`0x967e50`), with the thickness of the character screens' camera distance.
const OUTLINE: f32 = 0.783_784 * 0.003;

/// Colour source of the second texture stage.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Shade {
    Off,
    Ramp,
    White,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Pass {
    /// 1000 rigid, 1001 skinned; 1004 and 1005 are the same two with vertex colour. 1002 is rigid with vertex colour
    /// and without light.
    shader: u32,
    /// None when every pixel passes.
    alpha_ref: Option<u8>,
    pub cull_back: bool,
    pub blend: bool,
    pub depth_write: bool,
    lighting: bool,
    /// The first stage doubles the brightness.
    double: bool,
    shade: Shade,
    /// Characters cast their shadow on it.
    shadowed: bool,
    pub clamp: bool,
    pub nearest: bool,
    pub nearest_ramp: bool,
}

/// A parsed `.CT` file.
#[derive(Clone, PartialEq, Debug)]
pub struct Context {
    pub(crate) fill: Pass,
    /// The client turns this pass on whenever its shader is a toon shader, whatever `Enable` says (`0x9332b0`).
    pub(crate) outline: Option<Pass>,
}

/// None if the file needs another shader.
pub fn parse_context(bytes: &[u8]) -> Option<Context> {
    let sections = parse_props(bytes);
    let pass = |name: &str| {
        let s = sections.iter().find(|s| s.name == name)?;
        let is = |key, value| s.get(key) == Some(value);
        let shader = s.get("VertexShader")?.parse().ok()?;
        if !is("VSEnable", "1") || !matches!(shader, 1000..=1002 | 1004 | 1005) {
            return None;
        }
        let tested = is("RS_AlphaTestEnable", "1") && is("RS_AlphaFunc", "GREATER");
        // Maps also have other ways to blend and to mix two textures, which are not there yet.
        let known = match shader {
            1002 => {
                is("RS_ZEnable", "1")
                    && (is("RS_AlphaBlendEnable", "0")
                        || is("RS_SrcBlend", "SRCALPHA") && is("RS_DestBlend", "INVSRCALPHA"))
                    && (is("TSS0_ColorOp", "MODULATE") || is("TSS0_ColorOp", "MODULATE2X"))
                    && (is("TSS1_ColorOp", "DISABLE") || is("TSS1_ColorArg1", "CURRENT"))
            }
            _ => true,
        };
        if !known {
            return None;
        }
        Some(Pass {
            shader,
            alpha_ref: match tested {
                true => Some(s.get("RS_AlphaRef")?.parse().ok()?),
                false => None,
            },
            cull_back: is("RS_CullMode", "CCW"),
            blend: is("RS_AlphaBlendEnable", "1"),
            depth_write: is("RS_ZWriteEnable", "1"),
            lighting: is("RS_Lighting", "1"),
            double: is("TSS0_ColorOp", "MODULATE2X"),
            shade: match s.get("TSS1_ColorOp")? {
                "DISABLE" => Shade::Off,
                _ if is("TSS1_ColorArg1", "CURRENT") => Shade::Off,
                _ if is("TSS1_ColorArg1", "TFACTOR") => Shade::White,
                _ => Shade::Ramp,
            },
            shadowed: is("TSS3_ColorOp", "MODULATE"),
            clamp: is("TSS0_AddressU", "CLAMP"),
            nearest: is("TSS0_MagFilter", "POINT"),
            // The room shader has the character shadow there, always smooth (`0x967410`).
            nearest_ramp: shader != 1002 && is("TSS1_MagFilter", "POINT"),
        })
    };
    Some(Context {
        fill: pass("Pass0")?,
        outline: pass("Pass1"),
    })
}

impl Pass {
    /// The `Material` uniform of `model.wgsl`. Constants c12, c13 and c15 as in `0x509a90`.
    pub(crate) fn uniform(&self, m: &attr::Material) -> Vec<u8> {
        let (direction, ambient, light) = match self.lighting {
            true => (LIGHT_DIRECTION, AMBIENT, LIGHT_DIFFUSE),
            false => ([0.0; 3], 1.0, 1.0),
        };
        // The ambient part is clamped by itself first. Model alpha is 1 until something fades.
        let color: [f32; 3] = std::array::from_fn(|i| {
            let ambient = (ambient * m.ambient[i] + m.emissive[i]).clamp(0.0, 1.0);
            // The room shader has no diffuse part.
            match self.shader {
                1002 => ambient,
                _ => ambient + light * m.diffuse[i],
            }
        });
        let shade = match self.shade {
            Shade::Off => 0u32,
            Shade::Ramp => 1,
            Shade::White => 2,
        };
        let floats = direction
            .into_iter()
            .chain([OUTLINE])
            .chain(color)
            .chain([self.alpha_ref.map_or(-1.0, f32::from)]);
        let words = [
            shade,
            (self.shader >= 1002) as u32,
            self.shader.is_multiple_of(2) as u32,
            self.double as u32,
            self.shadowed as u32,
            0,
            0,
            0,
        ];
        floats
            .flat_map(f32::to_le_bytes)
            .chain(words.into_iter().flat_map(u32::to_le_bytes))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_assets::archive::Archive;
    use std::path::Path;

    #[test]
    fn contexts_of_the_character() {
        let mut ct = Archive::open(Path::new("../../data/chara/ct")).unwrap();
        let mut context = |name: &str| parse_context(&ct.read(name.as_bytes()).unwrap().unwrap());
        let skinned = context("BLEND_TOON.CT").unwrap();
        assert_eq!(
            (skinned.fill.shader, skinned.fill.alpha_ref),
            (1001, Some(50))
        );
        assert_eq!(skinned.fill.shade, Shade::Ramp);
        assert!(!skinned.fill.cull_back && !skinned.fill.clamp && skinned.outline.is_some());
        let hair = context("Alph_Vcolor3.CT").unwrap();
        assert!(hair.fill.shader == 1004 && hair.fill.clamp);
        assert!(context("blend_toon_cl.ct").unwrap().outline.is_none());
        assert!(context("charadef.ct").is_none());
    }

    #[test]
    fn contexts_of_the_room() {
        let mut ct = Archive::open(Path::new("../../data/map/ct")).unwrap();
        let mut context = |name: &str| parse_context(&ct.read(name.as_bytes()).unwrap().unwrap());
        let floor = context("MAP_COLOR_DEF.CT").unwrap();
        let pass = floor.fill;
        assert!(pass.shadowed && pass.cull_back && pass.depth_write && pass.clamp);
        assert!(!pass.blend && !pass.double && pass.shade == Shade::Off);
        assert!(floor.outline.is_none() && pass.alpha_ref.is_none());
        assert!(context("map_color_mix.ct").is_none() && context("map_color_g.ct").is_none());
        let furniture = context("MAP_COLOR_DEF_NOSHADOW.CT").unwrap();
        assert!(!furniture.fill.shadowed);
        let shadow = context("MAP_COLOR_SH.CT").unwrap().fill;
        assert!(shadow.blend && !shadow.depth_write && shadow.alpha_ref == Some(1));
        // Ambient 1 and diffuse 0.5 make 1: the diffuse part does not count.
        let material = attr::Material {
            node: vec![],
            context: vec![],
            textures: Default::default(),
            diffuse: [0.5, 0.5, 0.5, 1.0],
            ambient: [1.0, 1.0, 1.0, 0.0],
            specular: [0.0; 4],
            emissive: [0.0; 4],
            power: 0.0,
            visible: true,
        };
        let red = f32::from_le_bytes(*pass.uniform(&material)[16..].first_chunk().unwrap());
        assert_eq!(red, 1.0);
    }

    #[test]
    fn light_matches_the_traced_constants() {
        let mut ct = Archive::open(Path::new("../../data/chara/ct")).unwrap();
        let context = parse_context(&ct.read(b"BLEND_TOON.CT").unwrap().unwrap()).unwrap();
        let material = attr::Material {
            node: vec![],
            context: vec![],
            textures: Default::default(),
            diffuse: [0.5, 0.5, 0.5, 1.0],
            ambient: [0.25, 0.25, 0.25, 0.0],
            specular: [0.0; 4],
            emissive: [0.0; 4],
            power: 0.0,
            visible: true,
        };
        let bytes = context.fill.uniform(&material);
        assert_eq!(bytes.len(), 64);
        let red = f32::from_le_bytes(*bytes[16..].first_chunk().unwrap());
        assert!((red - 0.399_509_8).abs() < 1e-6);
    }
}
