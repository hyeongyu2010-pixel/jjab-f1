//! The game's GPU renderer: `gfx.js`, `sky.js` and `fx.js` on wgpu.
//!
//! Resources (meshes, textures, materials, instance sets) are retained and may
//! be added or removed at any time; they are uploaded on the next frame that
//! draws. Each frame the game clears the draw list, adds what should be seen,
//! sets the views and lets the host call [`Renderer::render`].
//!
//! World positions are `f64`. Everything sent to the GPU is relative to the
//! camera of the view being drawn, so large worlds do not jitter. Keep mesh
//! vertices small (local to the chunk) and put the offset in the transform.
mod atmosphere;
pub mod camera;
pub mod canvas;
pub mod fx;
mod gpu;
pub mod material;
pub mod mesh;
mod night;
mod post;
mod probe;
pub mod quality;
mod render;
mod scene;
pub mod shaders;
pub mod sky;

pub use atmosphere::{Atmosphere, MAP_WIDTH};
pub use camera::Camera;
pub use canvas::{Canvas2d, Color, FontId, ImageId, LineCap, LineJoin, Paint, PathBuilder};
pub use glam::{self, DMat4, DVec3, Mat4, Vec2, Vec3, Vec4};
pub use material::{Blend, Material, MaterialId, ShaderId, TextureData, TextureId};
pub use mesh::{Extra, MeshData, Skin, Vertex};
pub use night::{Beam, LampMap, MAX_BEAMS};
pub use probe::PROBE_VIEW;
pub use quality::Quality;
pub use scene::{DrawItem, Instance, InstanceSetId, Lod, MeshId};
pub use sky::Look;
pub use wgpu;

use scene::{Arena, InstanceSet, MaterialEntry, MeshEntry, Placed, TextureEntry};

/// Where a frame goes. `encoder` is submitted by the caller.
pub struct RenderTarget<'a> {
    pub adapter: &'a wgpu::Adapter,
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub encoder: &'a mut wgpu::CommandEncoder,
    pub view: &'a wgpu::TextureView,
    /// Must be an sRGB format; the renderer writes linear values.
    pub format: wgpu::TextureFormat,
    pub size: [u32; 2],
}

/// Features to request at device creation (those the adapter has).
pub fn optional_features(adapter: &wgpu::Adapter) -> wgpu::Features {
    // 2x and 8x MSAA of the HDR target.
    adapter.features() & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
}

/// Raise `base` to what the renderer needs, within the adapter's limits.
pub fn required_limits(adapter: &wgpu::Adapter, mut base: wgpu::Limits) -> wgpu::Limits {
    base.max_texture_dimension_2d = base
        .max_texture_dimension_2d
        .max(adapter.limits().max_texture_dimension_2d.min(8192));
    base
}

/// One camera and its per view effects.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub camera: Camera,
    /// 1 shows the picture, 0 is black.
    pub fade: f32,
    pub flash: f32,
    /// Red tint from damage.
    pub damage: f32,
    /// Speed lens distortion.
    pub warp: f32,
    /// Depth of field `[strength, focus distance]`.
    pub dof: Option<[f32; 2]>,
    /// The camera jumped: no motion blur this frame.
    pub cut: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            camera: Camera::default(),
            fade: 1.,
            flash: 0.,
            damage: 0.,
            warp: 0.,
            dof: None,
            cut: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Split {
    #[default]
    None,
    /// Player 1 on the left.
    LeftRight,
    /// Player 1 on top.
    TopBottom,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub draw_calls: u32,
    pub instances: u32,
    pub triangles: u64,
    pub internal_size: [u32; 2],
    pub msaa: u32,
    /// The device's largest 2D texture side.
    pub max_texture: u32,
}

/// The size of the whole 3D picture for a target of `target` pixels: the
/// target itself for `lines` 0, else `lines` high and as wide as the target's
/// shape asks. Never larger than `limit` on a side.
pub fn internal_size(target: [u32; 2], lines: u32, limit: u32) -> [u32; 2] {
    let [w, h] = target.map(|v| f64::from(v.max(1)));
    let mut size = match lines {
        0 => [w, h],
        _ => [f64::from(lines) * w / h, f64::from(lines)],
    };
    let over = size[0].max(size[1]) / f64::from(limit.max(2));
    if over > 1. {
        size = size.map(|v| v / over);
    }
    size.map(|v| (v.round() as u32).clamp(2, limit.max(2)))
}

/// GPU timestamps written between passes, for profiling. The device needs
/// `TIMESTAMP_QUERY_INSIDE_ENCODERS`.
pub struct Marks {
    pub set: wgpu::QuerySet,
    /// One entry per timestamp written: the work that ended there.
    pub labels: Vec<&'static str>,
    pub capacity: u32,
}

impl Marks {
    pub fn mark(&mut self, encoder: &mut wgpu::CommandEncoder, label: &'static str) {
        let at = self.labels.len() as u32;
        if at < self.capacity {
            encoder.write_timestamp(&self.set, at);
            self.labels.push(label);
        }
    }
}

pub type ShaderDecorator = fn(&str) -> Option<String>;

pub struct Renderer {
    /// Set to time the passes of the next frame.
    pub marks: Option<Marks>,
    meshes: Arena<MeshEntry>,
    textures: Arena<TextureEntry>,
    materials: Arena<MaterialEntry>,
    shaders: Vec<String>,
    sets: Arena<InstanceSet>,

    draws: Vec<DrawItem>,
    skinned: Vec<DrawItem>,
    set_draws: Vec<(InstanceSetId, u8)>,
    bones: Vec<[[f32; 4]; 4]>,

    /// Centre of the reflection cube (the player's car), when the quality
    /// preset has reflections.
    pub probe: Option<DVec3>,
    /// The weather; `None` renders the clear sky as ever.
    pub atmosphere: Option<Atmosphere>,
    /// Street lamps and head lamps, seen when `Look::night` is on. Change the
    /// map with `set_lamps`.
    pub(crate) lamps: Option<LampMap>,
    pub(crate) lamps_new: bool,
    pub beams: Vec<Beam>,
    pub(crate) decorator: Option<ShaderDecorator>,
    pub(crate) redecorate: bool,
    /// One view, or two for split screen.
    pub views: Vec<View>,
    pub split: Split,
    pub look: Look,
    /// Draw the sky and the 3D scene. Off for pure 2D screens.
    pub scene: bool,
    /// 2D drawing composited over the scene.
    pub canvas: Canvas2d,
    /// Lines of the 3D picture, whatever the target's size; 0 renders at the
    /// target's own pixels. The canvas is always drawn at the target's size.
    pub resolution: u32,
    quality: Quality,
    time: f32,
    stats: Stats,
    state: Option<render::State>,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new(Quality::HIGH)
    }
}

impl Renderer {
    pub fn set_lamps(&mut self, lamps: Option<LampMap>) {
        self.lamps = lamps;
        self.lamps_new = true;
    }

    pub fn new(quality: Quality) -> Self {
        Self {
            marks: None,
            meshes: Arena::default(),
            textures: Arena::default(),
            materials: Arena::default(),
            shaders: vec![String::new()],
            sets: Arena::default(),
            draws: Vec::new(),
            skinned: Vec::new(),
            set_draws: Vec::new(),
            bones: Vec::new(),
            probe: None,
            atmosphere: None,
            lamps: None,
            lamps_new: false,
            beams: Vec::new(),
            decorator: None,
            redecorate: false,
            views: vec![View::default()],
            split: Split::None,
            look: Look::default(),
            scene: true,
            canvas: Canvas2d::default(),
            resolution: 0,
            quality,
            time: 0.,
            stats: Stats::default(),
            state: None,
        }
    }

    /// Rewrites shader hooks before they are compiled (weather variants):
    /// given a shader's hooks, return others or `None` to keep them. Changing
    /// it on or off rebuilds the pipelines on the next frame.
    pub fn set_shader_decorator(&mut self, decorator: Option<ShaderDecorator>) {
        if self.decorator.is_some() != decorator.is_some() {
            self.decorator = decorator;
            self.redecorate = true;
        }
    }

    pub fn quality(&self) -> Quality {
        self.quality
    }

    pub fn set_quality(&mut self, quality: Quality) {
        self.quality = quality;
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Call when the graphics device is lost or replaced. Retained resources
    /// that were already uploaded must be added again.
    pub fn reset_device(&mut self) {
        self.state = None;
    }

    pub fn add_mesh(&mut self, data: MeshData) -> MeshId {
        MeshId(self.meshes.insert(MeshEntry::new(data)))
    }

    /// Replace a mesh's content. Buffers are reused while they are big enough.
    pub fn update_mesh(&mut self, id: MeshId, data: MeshData) {
        if let Some(entry) = self.meshes.get_mut(id.0) {
            entry.set(data);
        }
    }

    pub fn remove_mesh(&mut self, id: MeshId) {
        self.meshes.remove(id.0);
    }

    pub fn add_texture(&mut self, data: TextureData) -> TextureId {
        assert_eq!(data.rgba.len(), (data.width * data.height * 4) as usize);
        TextureId(self.textures.insert(TextureEntry {
            repeat: data.repeat,
            pending: Some(data),
            view: None,
            texture: None,
            anisotropy: 0,
        }))
    }

    /// Replace a texture's pixels. With the same size, format and mip setting
    /// the GPU texture is rewritten in place and materials are not rebound.
    pub fn update_texture(&mut self, id: TextureId, data: TextureData) {
        assert_eq!(data.rgba.len(), (data.width * data.height * 4) as usize);
        if let Some(entry) = self.textures.get_mut(id.0) {
            if entry.repeat != data.repeat {
                entry.repeat = data.repeat;
                self.materials.values_mut().for_each(|m| m.bind = None);
            }
            entry.pending = Some(data);
        }
    }

    /// Limit one texture's anisotropy below the preset's (0 removes the limit).
    pub fn set_texture_anisotropy(&mut self, id: TextureId, anisotropy: u16) {
        if let Some(entry) = self.textures.get_mut(id.0) {
            entry.anisotropy = anisotropy;
            self.materials.values_mut().for_each(|m| m.bind = None);
        }
    }

    pub fn remove_texture(&mut self, id: TextureId) {
        if self.textures.remove(id.0).is_some() {
            self.materials.values_mut().for_each(|m| m.bind = None);
        }
    }

    pub fn add_material(&mut self, material: Material) -> MaterialId {
        MaterialId(self.materials.insert(MaterialEntry {
            material,
            bind: None,
        }))
    }

    pub fn material(&self, id: MaterialId) -> Option<&Material> {
        Some(&self.materials.get(id.0)?.material)
    }

    pub fn material_mut(&mut self, id: MaterialId) -> Option<&mut Material> {
        let entry = self.materials.get_mut(id.0)?;
        entry.bind = None;
        Some(&mut entry.material)
    }

    pub fn remove_material(&mut self, id: MaterialId) {
        self.materials.remove(id.0);
    }

    /// Register WGSL hooks. The source may define either or both of
    /// `fn vertex_hook(v: ptr<function, VertexData>, inst: InstanceData)` and
    /// `fn surface_hook(s: ptr<function, Surface>, i: VsOut)`; see
    /// `shaders/mesh.wgsl` for the types and the bindings they can read.
    /// Positions there are camera relative (`+ g.camera.xyz` gives world).
    pub fn add_shader(&mut self, hooks: &str) -> ShaderId {
        // Reloading a track registers the same hooks again.
        if let Some(i) = self.shaders.iter().skip(1).position(|s| s == hooks) {
            return ShaderId(i as u32 + 1);
        }
        self.shaders.push(hooks.to_string());
        ShaderId(self.shaders.len() as u32 - 1)
    }

    /// Retain many instances. Each is drawn with the first level of detail
    /// whose distance it is within, and not at all beyond the last.
    pub fn add_instances(&mut self, lods: &[Lod], instances: &[Instance]) -> InstanceSetId {
        let bounds = lods
            .first()
            .and_then(|l| self.meshes.get(l.mesh.0))
            .map(|m| m.bounds);
        let instances = instances
            .iter()
            .map(|&instance| {
                let (center, radius) = match bounds {
                    Some(b) => scene::world_bounds(&instance.transform, b),
                    None => (instance.transform.w_axis.truncate(), 0.),
                };
                Placed {
                    instance,
                    center,
                    radius,
                }
            })
            .collect();
        InstanceSetId(self.sets.insert(InstanceSet {
            lods: lods.to_vec(),
            coarser: Vec::new(),
            instances,
            cast_shadow: true,
        }))
    }

    /// Stand-ins for the first level of detail by size on screen, finest
    /// first: a mesh serves the instances where a metre covers fewer than its
    /// number of pixels at the internal resolution.
    pub fn set_instance_detail(&mut self, id: InstanceSetId, coarser: &[(MeshId, f32)]) {
        if let Some(set) = self.sets.get_mut(id.0) {
            set.coarser = coarser.to_vec();
        }
    }

    /// Keep a whole set out of the shadow maps, whatever its materials say.
    pub fn set_instance_shadows(&mut self, id: InstanceSetId, cast: bool) {
        if let Some(set) = self.sets.get_mut(id.0) {
            set.cast_shadow = cast;
        }
    }

    pub fn remove_instances(&mut self, id: InstanceSetId) {
        self.sets.remove(id.0);
    }

    /// Upload pending meshes and textures now, for loading screens that draw
    /// no 3D scene yet. `render` does it otherwise.
    pub fn flush_uploads(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let mut state = self
            .state
            .take()
            .unwrap_or_else(|| render::State::new(device, queue));
        if render::upload_pending(self, &mut state) {
            self.materials.values_mut().for_each(|m| m.bind = None);
        }
        self.state = Some(state);
    }

    /// Forget last frame's draw list (retained resources stay).
    pub fn clear_frame(&mut self) {
        self.draws.clear();
        self.skinned.clear();
        self.set_draws.clear();
        self.bones.clear();
        self.canvas.clear();
    }

    pub fn draw(&mut self, mesh: MeshId, material: MaterialId, transform: DMat4) {
        self.draw_item(DrawItem {
            mesh,
            material,
            instance: transform.into(),
            views: !0,
        });
    }

    pub fn draw_item(&mut self, item: DrawItem) {
        self.draws.push(item);
    }

    /// Draw a mesh with a skin stream. `bones` map bind pose to model space.
    pub fn draw_skinned(&mut self, mut item: DrawItem, bones: &[Mat4]) {
        let bone_offset = self.bones.len() as u32;
        self.bones.extend(scene::bones_raw(bones));
        item.instance.param[0] = bone_offset as f32;
        self.skinned.push(item);
    }

    pub fn draw_instances(&mut self, set: InstanceSetId) {
        self.set_draws.push((set, !0));
    }

    /// Draw a retained set only in the views whose bit is set.
    pub fn draw_instances_in(&mut self, set: InstanceSetId, views: u8) {
        self.set_draws.push((set, views));
    }

    /// Record this frame into `target`. `dt` is the time since the last frame.
    pub fn render(&mut self, target: RenderTarget<'_>, dt: f32) -> Result<(), String> {
        if target.format == target.format.remove_srgb_suffix() {
            return Err(format!("target must be sRGB, got {:?}", target.format));
        }
        self.time += dt;
        render::render(self, target, dt)
    }
}
