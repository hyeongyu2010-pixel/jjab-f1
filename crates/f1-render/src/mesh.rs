//! Retained mesh data and a few primitives.
use bytemuck::{Pod, Zeroable};
use glam::Vec3;

/// Base vertex stream. Colors are linear and multiply the material color.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

impl Default for Vertex {
    fn default() -> Self {
        Self {
            position: [0.; 3],
            normal: [0., 1., 0.],
            uv: [0.; 2],
            color: [1.; 4],
        }
    }
}

/// Optional second stream for custom shader hooks (road, car zones, ...).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Extra {
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
}

/// Optional skinning stream.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Skin {
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}

#[derive(Clone, Debug, Default)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    /// Empty, or one per vertex.
    pub extra: Vec<Extra>,
    /// Empty, or one per vertex.
    pub skin: Vec<Skin>,
    /// Triangle list, counter-clockwise seen from the front.
    pub indices: Vec<u32>,
}

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub center: Vec3,
    pub radius: f32,
}

impl MeshData {
    pub fn bounds(&self) -> Bounds {
        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        for v in &self.vertices {
            let p = Vec3::from(v.position);
            min = min.min(p);
            max = max.max(p);
        }
        if self.vertices.is_empty() {
            return Bounds {
                center: Vec3::ZERO,
                radius: 0.,
            };
        }
        let center = (min + max) * 0.5;
        let radius = self
            .vertices
            .iter()
            .map(|v| Vec3::from(v.position).distance_squared(center))
            .fold(0., f32::max)
            .sqrt();
        Bounds { center, radius }
    }

    /// Area-weighted smooth normals over shared indices.
    pub fn compute_normals(&mut self) {
        let mut sum = vec![Vec3::ZERO; self.vertices.len()];
        for t in self.indices.as_chunks::<3>().0 {
            let [a, b, c] =
                [t[0], t[1], t[2]].map(|i| Vec3::from(self.vertices[i as usize].position));
            let n = (b - a).cross(c - a);
            for &i in t {
                sum[i as usize] += n;
            }
        }
        for (v, n) in self.vertices.iter_mut().zip(sum) {
            v.normal = n.normalize_or(Vec3::Y).into();
        }
    }

    /// Append another mesh (same optional streams).
    pub fn merge(&mut self, other: &MeshData) {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&other.vertices);
        self.extra.extend_from_slice(&other.extra);
        self.skin.extend_from_slice(&other.skin);
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    pub fn transform(&mut self, m: glam::Mat4) {
        let normal = glam::Mat3::from_mat4(m).inverse().transpose();
        for v in &mut self.vertices {
            v.position = m.transform_point3(v.position.into()).into();
            v.normal = (normal * Vec3::from(v.normal)).normalize_or_zero().into();
        }
    }

    pub fn colored(mut self, color: [f32; 4]) -> Self {
        for v in &mut self.vertices {
            v.color = color;
        }
        self
    }

    /// Grid over `(u, v)` in 0..=1. `f` returns position and normal. Front faces
    /// are where `du x dv` points.
    pub fn grid(nu: u32, nv: u32, mut f: impl FnMut(f32, f32) -> (Vec3, Vec3)) -> Self {
        let mut mesh = Self::default();
        for j in 0..=nv {
            for i in 0..=nu {
                let (u, v) = (i as f32 / nu as f32, j as f32 / nv as f32);
                let (position, normal) = f(u, v);
                mesh.vertices.push(Vertex {
                    position: position.into(),
                    normal: normal.into(),
                    uv: [u, v],
                    color: [1.; 4],
                });
            }
        }
        for j in 0..nv {
            for i in 0..nu {
                let a = j * (nu + 1) + i;
                let (b, c, d) = (a + 1, a + nu + 2, a + nu + 1);
                mesh.indices.extend([a, b, c, a, c, d]);
            }
        }
        mesh
    }

    pub fn cuboid(half: Vec3) -> Self {
        let mut mesh = Self::default();
        for (n, u) in [
            (Vec3::X, Vec3::NEG_Z),
            (Vec3::NEG_X, Vec3::Z),
            (Vec3::Y, Vec3::X),
            (Vec3::NEG_Y, Vec3::X),
            (Vec3::Z, Vec3::X),
            (Vec3::NEG_Z, Vec3::NEG_X),
        ] {
            let v = n.cross(u);
            mesh.merge(&Self::grid(1, 1, |s, t| {
                ((n + u * (s * 2. - 1.) + v * (t * 2. - 1.)) * half, n)
            }));
        }
        mesh
    }

    /// Flat square in the XZ plane facing +Y, UVs repeating `tiles` times.
    pub fn plane(half: f32, segments: u32, tiles: f32) -> Self {
        let mut mesh = Self::grid(segments, segments, |u, v| {
            (
                Vec3::new((u * 2. - 1.) * half, 0., (1. - v * 2.) * half),
                Vec3::Y,
            )
        });
        for v in &mut mesh.vertices {
            v.uv = [v.uv[0] * tiles, v.uv[1] * tiles];
        }
        mesh
    }

    pub fn sphere(radius: f32, slices: u32, stacks: u32) -> Self {
        Self::grid(slices, stacks, |u, v| {
            let a = u * std::f32::consts::TAU;
            let b = (v - 0.5) * std::f32::consts::PI;
            let n = Vec3::new(b.cos() * a.cos(), b.sin(), -b.cos() * a.sin());
            (n * radius, n)
        })
    }

    /// Open tube along +Y from 0 to `height`.
    pub fn cylinder(radius: f32, height: f32, segments: u32) -> Self {
        Self::grid(segments, 1, |u, v| {
            let a = u * std::f32::consts::TAU;
            let n = Vec3::new(a.cos(), 0., -a.sin());
            (n * radius + Vec3::Y * v * height, n)
        })
    }
}
