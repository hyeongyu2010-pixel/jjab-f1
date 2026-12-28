//! Retained resources and the per frame draw list (CPU side).
use crate::material::{Material, MaterialId, TextureData};
use crate::mesh::{Bounds, MeshData};
use bytemuck::{Pod, Zeroable};
use glam::{DMat4, DVec3, Mat4};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct MeshId(pub(crate) u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct InstanceSetId(pub(crate) u32);

const INDEX_BITS: u32 = 20;

/// Slot storage with generation checked ids, so meshes can be added and
/// removed at runtime and stale ids draw nothing.
pub(crate) struct Arena<T> {
    slots: Vec<(u32, Option<T>)>,
    free: Vec<u32>,
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
        }
    }
}

impl<T> Arena<T> {
    pub fn insert(&mut self, value: T) -> u32 {
        let index = match self.free.pop() {
            Some(i) => i,
            None => {
                assert!(self.slots.len() < 1 << INDEX_BITS, "too many resources");
                self.slots.push((0, None));
                self.slots.len() as u32 - 1
            }
        };
        let slot = &mut self.slots[index as usize];
        slot.1 = Some(value);
        slot.0 << INDEX_BITS | index
    }

    fn index(&self, id: u32) -> Option<usize> {
        let index = (id & ((1 << INDEX_BITS) - 1)) as usize;
        (self.slots.get(index)?.0 == id >> INDEX_BITS).then_some(index)
    }

    pub fn get(&self, id: u32) -> Option<&T> {
        self.slots[self.index(id)?].1.as_ref()
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut T> {
        let index = self.index(id)?;
        self.slots[index].1.as_mut()
    }

    pub fn remove(&mut self, id: u32) -> Option<T> {
        let index = self.index(id)?;
        let slot = &mut self.slots[index];
        let value = slot.1.take()?;
        slot.0 = (slot.0 + 1) & (u32::MAX >> INDEX_BITS);
        self.free.push(index as u32);
        Some(value)
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.slots.iter_mut().filter_map(|s| s.1.as_mut())
    }
}

pub(crate) struct MeshGpu {
    pub vertices: wgpu::Buffer,
    pub extra: Option<wgpu::Buffer>,
    pub skin: Option<wgpu::Buffer>,
    pub indices: wgpu::Buffer,
    pub count: u32,
}

pub(crate) struct MeshEntry {
    /// Waiting for upload.
    pub pending: Option<MeshData>,
    pub gpu: Option<MeshGpu>,
    pub bounds: Bounds,
    pub extra: bool,
    pub skin: bool,
}

impl MeshEntry {
    pub fn new(data: MeshData) -> Self {
        let mut entry = Self {
            pending: None,
            gpu: None,
            bounds: data.bounds(),
            extra: false,
            skin: false,
        };
        entry.set(data);
        entry
    }

    pub fn set(&mut self, data: MeshData) {
        assert!(
            data.extra.is_empty() || data.extra.len() == data.vertices.len(),
            "extra stream length"
        );
        assert!(
            data.skin.is_empty() || data.skin.len() == data.vertices.len(),
            "skin stream length"
        );
        self.bounds = data.bounds();
        self.extra = !data.extra.is_empty();
        self.skin = !data.skin.is_empty();
        self.pending = Some(data);
    }
}

pub(crate) struct TextureEntry {
    pub pending: Option<TextureData>,
    pub view: Option<wgpu::TextureView>,
    pub texture: Option<wgpu::Texture>,
    pub repeat: bool,
    /// Sampler anisotropy limit; 0 uses the quality preset's.
    pub anisotropy: u16,
}

pub(crate) struct MaterialEntry {
    pub material: Material,
    /// Rebuilt when `None`.
    pub bind: Option<wgpu::BindGroup>,
}

/// One instance of a retained instance set.
#[derive(Clone, Copy, Debug)]
pub struct Instance {
    pub transform: DMat4,
    /// Multiplies the vertex and material color.
    pub color: [f32; 4],
    /// Free values for shader hooks (`inst.param`).
    pub param: [f32; 4],
}

impl Default for Instance {
    fn default() -> Self {
        Self {
            transform: DMat4::IDENTITY,
            color: [1.; 4],
            param: [0.; 4],
        }
    }
}

impl From<DMat4> for Instance {
    fn from(transform: DMat4) -> Self {
        Self {
            transform,
            ..Default::default()
        }
    }
}

/// A level of detail: used while the camera is closer than `distance`.
#[derive(Clone, Copy, Debug)]
pub struct Lod {
    pub mesh: MeshId,
    pub material: MaterialId,
    pub distance: f32,
}

pub(crate) struct Placed {
    pub instance: Instance,
    /// World space bounding sphere.
    pub center: DVec3,
    pub radius: f32,
}

pub(crate) struct InstanceSet {
    pub lods: Vec<Lod>,
    /// See `Renderer::set_instance_detail`.
    pub coarser: Vec<(MeshId, f32)>,
    pub instances: Vec<Placed>,
    pub cast_shadow: bool,
}

pub(crate) fn world_bounds(transform: &DMat4, bounds: Bounds) -> (DVec3, f32) {
    let center = transform.transform_point3(bounds.center.as_dvec3());
    let scale = [transform.x_axis, transform.y_axis, transform.z_axis]
        .map(|a| a.truncate().length_squared())
        .into_iter()
        .fold(0f64, f64::max)
        .sqrt();
    (center, bounds.radius * scale as f32)
}

/// An object to draw this frame.
#[derive(Clone, Copy, Debug)]
pub struct DrawItem {
    pub mesh: MeshId,
    pub material: MaterialId,
    pub instance: Instance,
    /// Bit `i` set draws it in view `i`.
    pub views: u8,
}

/// GPU instance record.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct InstanceRaw {
    pub model: [[f32; 4]; 4],
    pub color: [f32; 4],
    pub param: [f32; 4],
}

impl InstanceRaw {
    /// The model matrix relative to the camera.
    pub fn new(instance: &Instance, camera: DVec3) -> Self {
        let mut model = instance.transform;
        model.w_axis -= camera.extend(0.);
        Self {
            model: model.as_mat4().to_cols_array_2d(),
            color: instance.color,
            param: instance.param,
        }
    }
}

pub(crate) fn bones_raw(bones: &[Mat4]) -> impl Iterator<Item = [[f32; 4]; 4]> + '_ {
    bones.iter().map(Mat4::to_cols_array_2d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_ids_do_not_resolve() {
        let mut arena = Arena::default();
        let a = arena.insert(1);
        assert_eq!(arena.remove(a), Some(1));
        let b = arena.insert(2);
        assert_ne!(a, b);
        assert_eq!(arena.get(a), None);
        assert_eq!(arena.get(b), Some(&2));
    }

    #[test]
    fn instances_stay_exact_far_from_the_origin() {
        let camera = DVec3::new(1.0e7, 0., -1.0e7);
        let at = camera + DVec3::new(0.001, 2., -5.);
        let raw = InstanceRaw::new(&DMat4::from_translation(at).into(), camera);
        assert!((raw.model[3][0] - 0.001).abs() < 1e-6);
        assert_eq!(raw.model[3][2], -5.);
    }
}
