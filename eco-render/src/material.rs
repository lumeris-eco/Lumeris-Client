//! What a `.CT` file and an attr material mean for drawing. Supported are files whose vertex shader is one of the
//! client's four toon shaders, or one of those for rooms, maps, the objects on them and effects.

use eco_assets::attr;
use eco_assets::props::parse_props;
use glam::Vec3;

/// The client's one light, `0x8bc110`: the way it travels unless a map has its own, colour, and the ambient render
/// state 0xff4c4c4c.
pub const LIGHT: Vec3 = Vec3::new(0.408_248, -0.408_248, 0.816_497);
const LIGHT_DIFFUSE: f32 = 0.65;
const AMBIENT: f32 = 76.0 / 255.0;

/// Colour source of the second texture stage.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Shade {
    Off,
    Ramp,
    White,
}

/// How a pixel goes over what is there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Blend {
    Off,
    Alpha,
    /// Adds light.
    Add,
    /// Adds what is there, tinted.
    Tint,
    /// Adds light, and what is there gets darker the less solid it is.
    Light,
}

/// A second picture that shows where the vertices are opaque.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Mix {
    Off,
    Colored,
    /// Without the vertex colour.
    Plain,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Pass {
    /// 1000 rigid, 1001 skinned; 1004 and 1005 are the same two with vertex colour. 1002 is rigid with vertex colour
    /// and without light; 1003 is the same for objects, which can fade, and 3 is that for skinned ones, with light if its
    /// file asks for it; 1 is 3 without vertex colour. 1007 is 1003 for two
    /// pictures, of which the object keeps its own opacity.
    shader: u32,
    /// None when every pixel passes.
    alpha_ref: Option<u8>,
    pub cull_back: bool,
    pub blend: Blend,
    pub depth_test: bool,
    pub depth_write: bool,
    lighting: bool,
    /// The first stage doubles the brightness.
    double: bool,
    /// The picture has no part in how solid it is.
    plain_alpha: bool,
    shade: Shade,
    mix: Mix,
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

impl Context {
    /// Needs a second picture.
    pub fn mixes(&self) -> bool {
        self.fill.mix != Mix::Off
    }

    /// For flat pictures in the world, whose states the client sets without a file: items on the ground (`0x8cc8e0`),
    /// weather (`0x89b3d0`) and the sun (`0x8c12b0`). `cut`: what is less solid is left out, and the rest hides what is
    /// behind it. `add`: it only gives light.
    pub fn flat(cut: Option<u8>, depth_test: bool, add: bool) -> Self {
        let fill = Pass {
            shader: 1003,
            alpha_ref: cut,
            cull_back: false,
            blend: if add { Blend::Add } else { Blend::Alpha },
            depth_test,
            depth_write: cut.is_some(),
            lighting: false,
            double: false,
            shade: Shade::Off,
            mix: Mix::Off,
            shadowed: false,
            clamp: true,
            nearest: false,
            nearest_ramp: false,
            plain_alpha: false,
        };
        Self {
            fill,
            outline: None,
        }
    }
}

/// None if the file needs another shader.
pub fn parse_context(bytes: &[u8]) -> Option<Context> {
    let sections = parse_props(bytes);
    let pass = |name: &str| {
        let s = sections.iter().find(|s| s.name == name)?;
        let is = |key, value| s.get(key) == Some(value);
        let shader = s.get("VertexShader")?.parse().ok()?;
        if !is("VSEnable", "1") || !matches!(shader, 1 | 3 | 1000..=1005 | 1007) {
            return None;
        }
        let tested = is("RS_AlphaTestEnable", "1") && is("RS_AlphaFunc", "GREATER");
        let blend = match (s.get("RS_AlphaBlendEnable")?, s.get("RS_DestBlend")?) {
            ("1", "ONE") => Blend::Add,
            ("1", "SRCCOLOR") => Blend::Tint,
            ("1", "SRCALPHA") => Blend::Light,
            ("1", _) => Blend::Alpha,
            _ => Blend::Off,
        };
        let map = matches!(shader, 1 | 3 | 1002 | 1003 | 1007);
        let mix = match s.get("TSS1_ColorOp")? {
            "BLENDDIFFUSEALPHA" if map && is("TSS2_ColorArg1", "DIFFUSE") => Mix::Colored,
            "BLENDDIFFUSEALPHA" if map => Mix::Plain,
            _ => Mix::Off,
        };
        // Clouds and some effects use the same shaders for more than this, which is not there yet.
        let plain = s.get("TSS0_ColorOp")?.starts_with("MODULATE")
            && !is("TSS0_ColorArg1", "CURRENT")
            && (is("TSS1_ColorOp", "DISABLE") || is("TSS1_ColorArg1", "CURRENT"));
        if map && (mix == Mix::Off && !plain || shader >= 1003 && !is("RS_Lighting", "0")) {
            return None;
        }
        Some(Pass {
            shader,
            alpha_ref: match tested {
                true => Some(s.get("RS_AlphaRef")?.parse().ok()?),
                false => None,
            },
            cull_back: is("RS_CullMode", "CCW"),
            blend,
            depth_test: !is("RS_ZEnable", "0"),
            depth_write: is("RS_ZWriteEnable", "1"),
            lighting: is("RS_Lighting", "1"),
            double: is("TSS0_ColorOp", "MODULATE2X"),
            plain_alpha: is("TSS0_AlphaOp", "SELECTARG1") && is("TSS0_AlphaArg1", "DIFFUSE"),
            shade: match s.get("TSS1_ColorOp")? {
                "DISABLE" => Shade::Off,
                _ if map => Shade::Off,
                _ if is("TSS1_ColorArg1", "CURRENT") => Shade::Off,
                _ if is("TSS1_ColorArg1", "TFACTOR") => Shade::White,
                _ => Shade::Ramp,
            },
            mix,
            // The sky has this stage too, but no shadow in it.
            shadowed: is("TSS3_ColorOp", "MODULATE") && !is("RS_ZEnable", "0"),
            clamp: is("TSS0_AddressU", "CLAMP"),
            nearest: is("TSS0_MagFilter", "POINT"),
            // The room shader has the character shadow there, always smooth (`0x967410`).
            nearest_ramp: !map && is("TSS1_MagFilter", "POINT"),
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
        let (ambient, light) = match self.lighting {
            true => (AMBIENT, LIGHT_DIFFUSE),
            false => (1.0, 1.0),
        };
        // The ambient part is clamped by itself first.
        let color: [f32; 3] = std::array::from_fn(|i| {
            let ambient = (ambient * m.ambient[i] + m.emissive[i]).clamp(0.0, 1.0);
            // Without light the shaders for maps have no diffuse part.
            match self.shader {
                1 | 3 | 1002 | 1003 | 1007 => ambient,
                _ => ambient + light * m.diffuse[i],
            }
        });
        let shade = match self.shade {
            Shade::Off => 0u32,
            Shade::Ramp => 1,
            Shade::White => 2,
        };
        // `blend.vsh` and `blend_color.vsh`: they have no ramp for it, and the second one leaves the colour out.
        let falling = |i: usize| match self.shader {
            1 if self.lighting => light * m.diffuse[i],
            3 if self.lighting => 1.0,
            _ => 0.0,
        };
        let lit = f32::from(self.lighting);
        let floats = [lit, falling(0), falling(1), falling(2)]
            .into_iter()
            .chain(color)
            .chain([self.alpha_ref.map_or(-1.0, f32::from)]);
        let words = [
            shade,
            !matches!(self.shader, 1 | 1000 | 1001) as u32,
            matches!(self.shader, 1000 | 1002 | 1003 | 1004 | 1007) as u32,
            self.double as u32,
            self.shadowed as u32,
            self.mix as u32,
            // How far the picture has moved, see `UV_OFFSET`.
            0,
            0,
            (self.shader != 1002) as u32,
            (self.shader == 1005) as u32,
            (self.shader == 1007) as u32,
            self.plain_alpha as u32,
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
        assert!(pass.blend == Blend::Off && !pass.double && pass.shade == Shade::Off);
        assert!(floor.outline.is_none() && pass.alpha_ref.is_none());
        let mixed = context("map_color_mix.ct").unwrap().fill;
        assert!(mixed.mix == Mix::Colored && mixed.shade == Shade::Off && mixed.shadowed);
        assert_eq!(context("map_color_g.ct").unwrap().fill.blend, Blend::Tint);
        assert!(context("map_color_vert_al.ct").is_none());
        let furniture = context("MAP_COLOR_DEF_NOSHADOW.CT").unwrap();
        assert!(!furniture.fill.shadowed);
        let shadow = context("MAP_COLOR_SH.CT").unwrap().fill;
        assert!(shadow.blend == Blend::Alpha && !shadow.depth_write && shadow.alpha_ref == Some(1));
        // Ambient 1 and diffuse 0.5 make 1: the diffuse part does not count.
        let material = attr::Material {
            node: vec![],
            context: vec![],
            movement: vec![],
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
    fn contexts_of_objects_and_the_sky() {
        let mut ct = Archive::open(Path::new("../../data/mapobj/ct")).unwrap();
        let mut context = |name: &str| parse_context(&ct.read(name).unwrap().unwrap()).unwrap();
        let grass = context("mapobj_color_arRef1.ct").fill;
        assert!(grass.shader == 1003 && !grass.cull_back && !grass.shadowed && !grass.clamp);
        assert_eq!(context("mapobj_color_move.ct").fill.shader, 3);
        let wall = context("mapobj_color_mix_noshadow_noalpha.ct").fill;
        assert!(wall.shader == 1007 && wall.mix == Mix::Colored && !wall.shadowed);
        let mut ct = Archive::open(Path::new("../../data/other/ct")).unwrap();
        let bytes = ct.read("other_color_sky.ct").unwrap().unwrap();
        let sky = parse_context(&bytes).unwrap().fill;
        assert!(!sky.depth_test && !sky.depth_write && !sky.shadowed);
    }

    #[test]
    fn contexts_of_effects() {
        let mut ct = Archive::open(Path::new("../../data/effect/ct")).unwrap();
        let mut context = |name: &str| {
            let context = parse_context(&ct.read(name).unwrap().unwrap()).unwrap();
            assert!(context.outline.is_none(), "{name}");
            context.fill
        };
        // The word means that both sides are drawn.
        let ring = context("effect_cull.ct");
        assert!(ring.shader == 1 && ring.blend == Blend::Light && !ring.cull_back);
        assert!(ring.lighting && ring.double && ring.plain_alpha && !ring.depth_write);
        let cut = context("effect_alpha_test_on.ct");
        assert!(cut.alpha_ref == Some(64) && cut.depth_write && cut.clamp && !cut.plain_alpha);
        let colored = context("effect_vcolor.ct");
        assert!(colored.shader == 3 && !colored.lighting && colored.blend == Blend::Light);
        for name in [
            "effect",
            "effect_alpha",
            "effect_alpha_cull",
            "effect_alpha_test_on_no_cull",
            "effect_catalyst",
            "effect_cull_clamp",
            "effect_dice",
            "effect_mapcl",
            "effect_vcolor_alpha",
            "effect_vcolor_alpha_cull",
            "effect_zwriteenable_on",
        ] {
            context(&format!("{name}.ct"));
        }
    }

    #[test]
    fn light_matches_the_traced_constants() {
        let mut ct = Archive::open(Path::new("../../data/chara/ct")).unwrap();
        let context = parse_context(&ct.read(b"BLEND_TOON.CT").unwrap().unwrap()).unwrap();
        let material = attr::Material {
            node: vec![],
            context: vec![],
            movement: vec![],
            textures: Default::default(),
            diffuse: [0.5, 0.5, 0.5, 1.0],
            ambient: [0.25, 0.25, 0.25, 0.0],
            specular: [0.0; 4],
            emissive: [0.0; 4],
            power: 0.0,
            visible: true,
        };
        let bytes = context.fill.uniform(&material);
        assert_eq!(bytes.len(), 80);
        let red = f32::from_le_bytes(*bytes[16..].first_chunk().unwrap());
        assert!((red - 0.399_509_8).abs() < 1e-6);
    }
}
