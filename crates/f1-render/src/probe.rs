//! The reflection cube around `Renderer::probe` (`main.js` reflect()): drawn
//! with the mesh pipelines, a few faces a frame, and sampled by shader hooks as
//! `probe_map` when `g.fog_sun.w` is 1.
use crate::camera::Camera;
use crate::gpu::{Globals, Gpu, DEPTH, HDR};
use glam::{DVec3, Vec3};

/// The view bit of the cube: clear it in `DrawItem::views` to keep an object
/// out of the reflection.
pub const PROBE_VIEW: u8 = 0x80;

/// Face size and faces redrawn per frame by `Quality::reflections`.
const SIZES: [u32; 4] = [0, 256, 512, 1024];
const RATES: [u32; 4] = [0, 1, 2, 3];

pub(crate) fn face_size(reflections: u32) -> u32 {
    SIZES[reflections.min(3) as usize]
}

/// Layer `i` of the cube holds the view along `DIRECTIONS[i]`. Sampling it with
/// `(-d.x, d.y, d.z)` returns what lies in world direction `d`.
const DIRECTIONS: [(Vec3, Vec3); 6] = [
    (Vec3::NEG_X, Vec3::Y),
    (Vec3::X, Vec3::Y),
    (Vec3::Y, Vec3::NEG_Z),
    (Vec3::NEG_Y, Vec3::Z),
    (Vec3::Z, Vec3::Y),
    (Vec3::NEG_Z, Vec3::Y),
];

pub(crate) fn face_camera(position: DVec3, face: usize) -> Camera {
    let (direction, up) = DIRECTIONS[face];
    Camera {
        position,
        target: position + direction.as_dvec3(),
        up,
        fov: 90.,
        near: 0.4,
        far: 1600.,
    }
}

pub(crate) struct Probe {
    pub level: usize,
    pub samples: u32,
    pub cube: wgpu::TextureView,
    pub faces: Vec<wgpu::TextureView>,
    /// Multisampled colour resolved into the face, when the scene uses MSAA.
    pub multisampled: Option<wgpu::TextureView>,
    pub depth: wgpu::TextureView,
    pub globals: [wgpu::Buffer; 6],
    next: u32,
    filled: u32,
}

impl Probe {
    pub fn level(reflections: u32) -> usize {
        reflections.min(3) as usize
    }

    pub fn new(gpu: &Gpu, level: usize, samples: u32) -> Self {
        let size = SIZES[level];
        let texture = |label, layers, samples, format, usage| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: layers,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let color = texture(
            "probe",
            6,
            1,
            HDR,
            attachment | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        Self {
            level,
            samples,
            cube: color.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::Cube),
                ..Default::default()
            }),
            faces: (0..6)
                .map(|layer| {
                    color.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: layer,
                        array_layer_count: Some(1),
                        ..Default::default()
                    })
                })
                .collect(),
            multisampled: (samples > 1).then(|| {
                texture("probe msaa", 1, samples, HDR, attachment).create_view(&Default::default())
            }),
            depth: texture("probe depth", 1, samples, DEPTH, attachment)
                .create_view(&Default::default()),
            globals: std::array::from_fn(|_| {
                gpu.empty_buffer(size_of::<Globals>() as u64, wgpu::BufferUsages::UNIFORM)
            }),
            next: 0,
            filled: 0,
        }
    }

    /// The faces to redraw this frame: all six at first, then a few.
    pub fn advance(&mut self) -> Vec<usize> {
        let count = if self.filled < 6 {
            6
        } else {
            RATES[self.level]
        };
        (0..count)
            .map(|_| {
                let face = self.next as usize;
                self.next = (self.next + 1) % 6;
                self.filled = (self.filled + 1).min(6);
                face
            })
            .collect()
    }
}
