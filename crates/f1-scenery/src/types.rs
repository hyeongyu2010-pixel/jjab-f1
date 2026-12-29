//! Plain CPU output. Layouts follow `f1-render` (`Vertex`, `Extra`,
//! `MeshData`, `TextureData`, `Material`, `Instance`, `Lod`) so that upload is
//! a field-by-field copy.

use glam::{DMat4, DVec3};

/// Same layout as `f1_render::Vertex`. Colors are linear.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

/// Same layout as `f1_render::Extra`. Meaning depends on [`Shader`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Extra {
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
}

/// Triangle list, counter-clockwise seen from the front.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    /// Empty, or one per vertex.
    pub extra: Vec<Extra>,
    pub indices: Vec<u32>,
}

/// Axis aligned box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: DVec3,
    pub max: DVec3,
}

impl Aabb {
    pub const EMPTY: Self = Self {
        min: DVec3::INFINITY,
        max: DVec3::NEG_INFINITY,
    };

    pub fn add(&mut self, p: DVec3) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
    }

    pub fn center(&self) -> DVec3 {
        (self.min + self.max) * 0.5
    }

    pub fn radius(&self) -> f64 {
        (self.max - self.min).length() * 0.5
    }
}

impl Mesh {
    pub fn bounds(&self, transform: &DMat4) -> Aabb {
        let mut b = Aabb::EMPTY;
        for v in &self.vertices {
            let p = DVec3::new(
                f64::from(v.position[0]),
                f64::from(v.position[1]),
                f64::from(v.position[2]),
            );
            b.add(transform.transform_point3(p));
        }
        b
    }

    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }
}

/// Which surface hook draws a material (see [`crate::shaders`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shader {
    #[default]
    Standard,
    Road,
    Terrain,
    Ad,
    Crowd,
    Leaf,
    Mountains,
    Water,
    Grass,
    Rock,
    Cactus,
    RacingLine,
    Beacon,
    Street,
    Facade,
    Concrete,
    /// `user[0]`: at night the emissive light grows by x times, and y times
    /// the surface's colour is added.
    Glow,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Blend {
    #[default]
    Opaque,
    /// Alpha test against `alpha_cutoff`.
    Mask,
    Alpha,
    Additive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextureId(pub usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MaterialId(pub usize);

/// A generated image. Row 0 of `rgba` is `v = 0`, so the UVs in the meshes
/// (which are the ones three.js used) sample it directly.
#[derive(Clone, Debug)]
pub struct Texture {
    pub name: &'static str,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Color data; false for noise and normal maps.
    pub srgb: bool,
    pub repeat: bool,
    pub mipmaps: bool,
    pub anisotropy: u32,
    /// Canvas textures are drawn top-down and stored flipped.
    pub canvas: bool,
}

/// three.js `MeshStandardMaterial` parameters plus shader hook inputs.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub shader: Shader,
    /// Linear RGB and opacity.
    pub color: [f32; 4],
    pub roughness: f32,
    pub metalness: f32,
    /// Linear radiance added to the lit color (color times intensity).
    pub emissive: [f32; 3],
    /// Slot 0 is the color map (or hook texture 0).
    pub textures: [Option<TextureId>; 4],
    /// Emissive map (leaderboard screen only).
    pub emissive_map: Option<TextureId>,
    /// `m.user[0..8]` in the hooks.
    pub user: [[f32; 4]; 8],
    pub blend: Blend,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub unlit: bool,
    pub fog: bool,
    pub depth_write: bool,
    pub depth_test: bool,
    /// Positive values pull toward the camera.
    pub depth_bias: i32,
    pub order: i16,
    /// Flat shading (the normals in the mesh are already per face).
    pub flat: bool,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            shader: Shader::Standard,
            color: [1.0; 4],
            roughness: 1.0,
            metalness: 0.0,
            emissive: [0.0; 3],
            textures: [None; 4],
            emissive_map: None,
            user: [[0.0; 4]; 8],
            blend: Blend::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            unlit: false,
            fog: true,
            depth_write: true,
            depth_test: true,
            depth_bias: 0,
            order: 0,
            flat: false,
        }
    }
}

/// Runtime motion of a chunk or instance group.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Anim {
    #[default]
    None,
    /// Ferris wheel rim: draw with `transform * rotation_z(angle)`,
    /// `angle += dt * 0.03`.
    Wheel,
    /// A distant stand-in for this circuit around the city, hidden while the
    /// circuit itself is shown.
    StandIn(u8),
    /// Small detail, drawn only within this distance.
    Near(f32),
}

/// One retained mesh.
#[derive(Clone, Debug)]
pub struct Chunk {
    /// Which part of the original built it (`road`, `terrain`, `armco`, ...).
    pub label: &'static str,
    pub mesh: Mesh,
    pub material: MaterialId,
    pub transform: DMat4,
    /// World space.
    pub bounds: Aabb,
    pub cast_shadow: bool,
    pub receive_shadow: bool,
    pub anim: Anim,
}

/// One instance, as `f1_render::Instance`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    pub transform: DMat4,
    pub color: [f32; 4],
    /// Shader hook values (`inst.param`).
    pub param: [f32; 4],
}

impl Instance {
    pub fn new(transform: DMat4) -> Self {
        Self {
            transform,
            color: [1.0; 4],
            param: [0.0; 4],
        }
    }
}

/// A level of detail: used while the camera is closer than `distance`.
#[derive(Clone, Debug)]
pub struct Lod {
    pub mesh: Mesh,
    pub material: MaterialId,
    pub distance: f32,
}

#[derive(Clone, Debug)]
pub struct InstanceGroup {
    pub label: &'static str,
    /// Nearest first. Beyond the last distance nothing is drawn.
    pub lods: Vec<Lod>,
    /// Coarser stand-ins for the first level, finest first: a mesh serves
    /// instances where a metre covers fewer than its number of pixels.
    pub coarser: Vec<(Mesh, f32)>,
    pub instances: Vec<Instance>,
    pub bounds: Aabb,
    /// Centroid of the instance origins (tree LOD uses it).
    pub center: DVec3,
    pub cast_shadow: bool,
    pub receive_shadow: bool,
    pub anim: Anim,
}

impl InstanceGroup {
    pub fn triangles(&self) -> usize {
        self.lods.first().map_or(0, |l| l.mesh.triangles()) * self.instances.len()
    }
}

/// Graphics preset values that change what gets built (`gfx.js` `PRESETS`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Detail {
    pub trees: f64,
    pub crowd: f64,
    /// Use the detailed spectator mesh.
    pub person_detail: bool,
    pub grass: f64,
    pub aniso: u32,
    pub tree_near: f64,
    pub shadow_far: f64,
    pub far: f64,
}

impl Detail {
    const fn new(v: [f64; 6], person_detail: bool, aniso: u32) -> Self {
        let [trees, crowd, grass, tree_near, shadow_far, far] = v;
        Self {
            trees,
            crowd,
            person_detail,
            grass,
            aniso,
            tree_near,
            shadow_far,
            far,
        }
    }

    pub const LOW: Self = Self::new([0.45, 0.15, 0.0, 40.0, 90.0, 0.6], false, 4);
    pub const MID: Self = Self::new([0.7, 0.4, 0.25, 80.0, 160.0, 0.8], true, 8);
    pub const HIGH: Self = Self::new([1.0, 0.7, 0.5, 130.0, 260.0, 1.0], true, 16);
    pub const ULTRA: Self = Self::new([1.0, 1.0, 0.8, 230.0, 380.0, 1.0], true, 16);
    pub const EXTREME: Self = Self::new([1.25, 1.4, 1.5, 420.0, 620.0, 1.3], true, 16);
}

impl Default for Detail {
    fn default() -> Self {
        Self::HIGH
    }
}
