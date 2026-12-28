//! Materials mirror three.js MeshStandardMaterial / MeshPhysicalMaterial.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct TextureId(pub(crate) u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct MaterialId(pub(crate) u32);

/// A WGSL hook module registered with `Renderer::add_shader`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct ShaderId(pub(crate) u32);

impl ShaderId {
    pub const STANDARD: Self = Self(0);
}

/// Tightly packed RGBA8 image. Mip levels are generated on upload.
#[derive(Clone, Debug)]
pub struct TextureData {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Color data (sampled as linear); false for normal and mask maps.
    pub srgb: bool,
    pub repeat: bool,
    pub mipmaps: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Blend {
    #[default]
    Opaque,
    /// Alpha test against `alpha_cutoff`.
    Mask,
    /// Straight alpha, sorted back to front.
    Alpha,
    Additive,
    Premultiplied,
}

impl Blend {
    pub fn transparent(self) -> bool {
        matches!(self, Self::Alpha | Self::Additive | Self::Premultiplied)
    }
}

#[derive(Clone, Debug)]
pub struct Material {
    pub shader: ShaderId,
    /// Linear RGB and opacity.
    pub color: [f32; 4],
    pub roughness: f32,
    pub metalness: f32,
    /// Linear radiance added to the lit color.
    pub emissive: [f32; 3],
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    /// Slot 0 multiplies the color, slot 1 is a tangent space normal map.
    /// Slots 2 and 3 are for shader hooks.
    pub textures: [Option<TextureId>; 4],
    pub normal_scale: f32,
    pub uv_scale: [f32; 2],
    /// `m.user[0..8]` in shader hooks.
    pub user: [[f32; 4]; 8],
    pub blend: Blend,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub unlit: bool,
    pub fog: bool,
    pub cast_shadow: bool,
    pub receive_shadow: bool,
    pub depth_write: Option<bool>,
    /// False draws over everything already there (three.js `depthTest`).
    pub depth_test: bool,
    /// Texture slot whose color multiplies `emissive` (three.js `emissiveMap`).
    pub emissive_map: Option<u8>,
    /// Light with the face normal (three.js `flatShading`).
    pub flat: bool,
    /// Positive values pull toward the camera (three.js negative polygonOffset).
    pub depth_bias: i32,
    /// Lower draws first within the opaque or transparent group.
    pub order: i16,
    /// Write alpha 0 so camera motion blur leaves this surface sharp.
    pub motion_mask: bool,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            shader: ShaderId::STANDARD,
            color: [1.; 4],
            roughness: 1.,
            metalness: 0.,
            emissive: [0.; 3],
            clearcoat: 0.,
            clearcoat_roughness: 0.,
            textures: [None; 4],
            normal_scale: 1.,
            uv_scale: [1.; 2],
            user: [[0.; 4]; 8],
            blend: Blend::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            unlit: false,
            fog: true,
            cast_shadow: true,
            receive_shadow: true,
            depth_write: None,
            depth_test: true,
            emissive_map: None,
            flat: false,
            depth_bias: 0,
            order: 0,
            motion_mask: false,
        }
    }
}

impl Material {
    pub fn standard(color: [f32; 3], roughness: f32, metalness: f32) -> Self {
        Self {
            color: [color[0], color[1], color[2], 1.],
            roughness,
            metalness,
            ..Default::default()
        }
    }
}

/// sRGB hex such as `0xfff5df` to linear RGB (three.js `new Color(hex)`).
pub fn hex_linear(rgb: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| srgb_to_linear(((rgb >> shift) & 255) as f32 / 255.))
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1. / 2.4) - 0.055
    }
}

/// Box-filtered mip chain including the base level. sRGB data is averaged linearly.
pub(crate) fn mip_chain(t: &TextureData) -> Vec<(u32, u32, Vec<u8>)> {
    let mut chain = vec![(t.width, t.height, t.rgba.clone())];
    if !t.mipmaps {
        return chain;
    }
    let lut: [f32; 256] = std::array::from_fn(|i| {
        let c = i as f32 / 255.;
        if t.srgb {
            srgb_to_linear(c)
        } else {
            c
        }
    });
    loop {
        let (w, h, src) = chain.last().expect("base level");
        let (w, h) = (*w, *h);
        if w == 1 && h == 1 {
            return chain;
        }
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut out = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let mut sum = 0.;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let sx = (x * 2 + dx).min(w - 1);
                        let sy = (y * 2 + dy).min(h - 1);
                        let v = src[((sy * w + sx) * 4 + c) as usize];
                        sum += if c < 3 {
                            lut[v as usize]
                        } else {
                            v as f32 / 255.
                        };
                    }
                    let mut v = sum / 4.;
                    if c < 3 && t.srgb {
                        v = linear_to_srgb(v);
                    }
                    out[((y * nw + x) * 4 + c) as usize] = (v * 255. + 0.5) as u8;
                }
            }
        }
        chain.push((nw, nh, out));
    }
}
