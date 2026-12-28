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

    /// Share identical vertices and drop unused ones. Triangles keep their
    /// order; the vertex shader runs once for what was several copies.
    pub fn weld(&mut self) {
        let mut seen = std::collections::HashMap::with_capacity(self.vertices.len());
        let mut out = MeshData::default();
        for index in std::mem::take(&mut self.indices) {
            let i = index as usize;
            let mut key = [0u8; size_of::<Vertex>() + size_of::<Extra>() + size_of::<Skin>()];
            let (vertex, rest) = key.split_at_mut(size_of::<Vertex>());
            vertex.copy_from_slice(bytemuck::bytes_of(&self.vertices[i]));
            let (extra, skin) = rest.split_at_mut(size_of::<Extra>());
            if let Some(e) = self.extra.get(i) {
                extra.copy_from_slice(bytemuck::bytes_of(e));
            }
            if let Some(s) = self.skin.get(i) {
                skin.copy_from_slice(&bytemuck::bytes_of(s)[..skin.len()]);
            }
            let new = *seen.entry(key).or_insert_with(|| {
                out.vertices.push(self.vertices[i]);
                out.extra.extend(self.extra.get(i));
                out.skin.extend(self.skin.get(i));
                out.vertices.len() as u32 - 1
            });
            out.indices.push(new);
        }
        *self = out;
    }

    /// Order triangles so that neighbours reuse the post-transform cache
    /// (Sander et al., "Tipsify"). Only for meshes drawn without blending,
    /// where the order of triangles cannot be seen.
    pub fn order_for_cache(&mut self) {
        const CACHE: u32 = 16;
        let count = self.vertices.len();
        let mut live = vec![0u32; count];
        for &i in &self.indices {
            live[i as usize] += 1;
        }
        let mut first = vec![0usize; count + 1];
        for v in 0..count {
            first[v + 1] = first[v] + live[v] as usize;
        }
        let mut fill = first.clone();
        let mut around = vec![0u32; self.indices.len()];
        for (at, &i) in self.indices.iter().enumerate() {
            around[fill[i as usize]] = at as u32 / 3;
            fill[i as usize] += 1;
        }
        let mut done = vec![false; self.indices.len() / 3];
        let mut stamp = vec![0u32; count];
        let mut time = CACHE + 1;
        let mut out = Vec::with_capacity(self.indices.len());
        let (mut stack, mut ring) = (Vec::new(), Vec::new());
        let mut cursor = 0;
        let mut fan = (count > 0).then_some(0);
        while let Some(f) = fan {
            ring.clear();
            for &t in &around[first[f]..first[f + 1]] {
                if std::mem::replace(&mut done[t as usize], true) {
                    continue;
                }
                for &v in &self.indices[t as usize * 3..][..3] {
                    out.push(v);
                    stack.push(v as usize);
                    ring.push(v as usize);
                    let v = v as usize;
                    live[v] -= 1;
                    if time - stamp[v] > CACHE {
                        stamp[v] = time;
                        time += 1;
                    }
                }
            }
            // The neighbour longest in the cache that will still be in it
            // after its own triangles.
            let age = |v: usize| {
                let age = time - stamp[v];
                if age + 2 * live[v] <= CACHE {
                    age
                } else {
                    0
                }
            };
            fan = ring
                .iter()
                .copied()
                .filter(|&v| live[v] > 0)
                .max_by_key(|&v| age(v))
                .or_else(|| std::iter::from_fn(|| stack.pop()).find(|&v| live[v] > 0))
                .or_else(|| {
                    while cursor < count && live[cursor] == 0 {
                        cursor += 1;
                    }
                    (cursor < count).then_some(cursor)
                });
        }
        self.indices = out;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn corners(mesh: &MeshData) -> Vec<[[u32; 3]; 3]> {
        let mut all: Vec<_> = mesh
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| t.map(|i| mesh.vertices[i as usize].position.map(f32::to_bits)))
            .collect();
        all.sort_unstable();
        all
    }

    /// Vertex shader runs with a 16 entry FIFO cache.
    fn misses(indices: &[u32]) -> usize {
        let mut cache = std::collections::VecDeque::new();
        let mut misses = 0;
        for i in indices {
            if !cache.contains(i) {
                misses += 1;
                cache.push_back(*i);
                if cache.len() > 16 {
                    cache.pop_front();
                }
            }
        }
        misses
    }

    #[test]
    fn welding_and_ordering_keep_the_triangles_and_save_vertex_work() {
        let grid = MeshData::grid(40, 40, |u, v| (Vec3::new(u, v, 0.), Vec3::Z));
        // Unshared corners, as the original's non-indexed parts come.
        let mut mesh = MeshData {
            vertices: grid
                .indices
                .iter()
                .map(|&i| grid.vertices[i as usize])
                .collect(),
            indices: (0..grid.indices.len() as u32).collect(),
            ..Default::default()
        };
        mesh.weld();
        assert_eq!(mesh.vertices.len(), grid.vertices.len());
        assert_eq!(corners(&mesh), corners(&grid));
        let before = misses(&mesh.indices);
        mesh.order_for_cache();
        assert_eq!(corners(&mesh), corners(&grid));
        assert!(misses(&mesh.indices) * 4 < before * 3, "{before}");
    }
}
