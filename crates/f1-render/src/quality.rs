//! Graphics presets, `gfx.js` PRESETS.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    pub name: &'static str,
    /// Internal resolution relative to the engine frame.
    pub scale: f32,
    /// MSAA samples of the HDR target; 0 uses FXAA instead.
    pub msaa: u32,
    /// Shadow cascades, 1..=4.
    pub cascades: u32,
    pub shadow_size: u32,
    pub shadow_far: f32,
    /// 0 off, 1 half resolution, 2 and 3 full resolution with more samples.
    pub ao: u32,
    pub bloom: bool,
    pub blur: f32,
    pub reflections: u32,
    pub grass: f32,
    pub trees: f32,
    pub tree_near: f32,
    pub crowd: f32,
    pub far: f32,
    pub rays: bool,
    pub aniso: u16,
    pub particles: f32,
    /// Lens effects and depth of field when above 0.
    pub detail: u32,
    pub npc: u32,
}

macro_rules! preset {
    ($name:literal, $scale:expr, $msaa:expr, $casc:expr, $shadow:expr, $far:expr, $ao:expr, $blur:expr,
     $refl:expr, $grass:expr, $trees:expr, $near:expr, $crowd:expr, $draw:expr, $rays:expr, $aniso:expr,
     $parts:expr, $detail:expr, $npc:expr) => {
        Quality {
            name: $name,
            scale: $scale,
            msaa: $msaa,
            cascades: $casc,
            shadow_size: $shadow,
            shadow_far: $far,
            ao: $ao,
            bloom: true,
            blur: $blur,
            reflections: $refl,
            grass: $grass,
            trees: $trees,
            tree_near: $near,
            crowd: $crowd,
            far: $draw,
            rays: $rays,
            aniso: $aniso,
            particles: $parts,
            detail: $detail,
            npc: $npc,
        }
    };
}

#[rustfmt::skip]
impl Quality {
    pub const LOW: Self = preset!("낮음", 0.8, 0, 1, 1024, 90., 0, 0.0, 0, 0.0, 0.45, 40., 0.15, 0.6, false, 4, 0.4, 0, 3);
    pub const MID: Self = preset!("중간", 1.0, 2, 2, 1024, 160., 0, 0.5, 0, 0.25, 0.7, 80., 0.4, 0.8, false, 8, 0.7, 1, 6);
    pub const HIGH: Self = preset!("높음", 1.0, 4, 3, 2048, 260., 1, 0.7, 1, 0.5, 1.0, 130., 0.7, 1.0, true, 16, 1.0, 1, 10);
    pub const ULTRA: Self = preset!("울트라", 1.25, 4, 3, 4096, 380., 2, 0.8, 2, 0.8, 1.0, 230., 1.0, 1.0, true, 16, 1.3, 2, 16);
    pub const EXTREME: Self = preset!("익스트림", 1.5, 8, 4, 4096, 620., 3, 0.8, 3, 1.5, 1.25, 420., 1.4, 1.3, true, 16, 1.6, 2, 22);
    pub const PRESETS: [(&'static str, Self); 5] = [
        ("low", Self::LOW),
        ("mid", Self::MID),
        ("high", Self::HIGH),
        ("ultra", Self::ULTRA),
        ("extreme", Self::EXTREME),
    ];
}

impl Quality {
    pub fn by_key(key: &str) -> Option<Self> {
        Self::PRESETS
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, q)| *q)
    }

    /// `guessPreset`, fed with the adapter name instead of the WebGL string.
    pub fn guess(adapter_name: &str) -> Self {
        let name = adapter_name.to_ascii_uppercase();
        let any = |list: &[&str]| list.iter().any(|s| name.contains(s));
        if any(&["RTX 4090", "RTX 5080", "RTX 5090"]) {
            Self::EXTREME
        } else if any(&[
            "RTX 307", "RTX 308", "RTX 407", "RTX 408", "RTX 50", "RX 79", "RX 69", "RX 90",
        ]) {
            Self::ULTRA
        } else if any(&["RTX", "RX 6", "RX 7"])
            || (1..=5).any(|n| {
                ["PRO", "MAX", "ULTRA"]
                    .iter()
                    .any(|t| name.contains(&format!("M{n} {t}")))
            })
        {
            Self::HIGH
        } else if any(&["SWIFTSHADER", "LLVMPIPE", "MALI", "ADRENO", "POWERVR"]) {
            Self::LOW
        } else {
            Self::MID
        }
    }
}
