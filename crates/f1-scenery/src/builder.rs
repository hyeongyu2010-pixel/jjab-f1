//! Collects chunks, instance groups, materials and textures while the parts of
//! `scenery.js` run.

use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_gen::geom::{DVec3, Geo};
use glam::{DMat4, DQuat};

use crate::prims;
use crate::types::*;

/// `new THREE.Color('#rrggbb')`: sRGB hex to linear.
pub fn hex(s: &str) -> [f32; 3] {
    let h = s.trim_start_matches('#');
    let v = if h.len() == 3 {
        let n = u32::from_str_radix(h, 16).unwrap_or(0);
        [(n >> 8) & 15, (n >> 4) & 15, n & 15].map(|c| c * 17)
    } else {
        let n = u32::from_str_radix(h, 16).unwrap_or(0);
        [(n >> 16) & 255, (n >> 8) & 255, n & 255]
    };
    v.map(|c| {
        let c = f64::from(c) / 255.0;
        (if c < 0.04045 {
            c * 0.077_399_380_8
        } else {
            (c * 0.947_867_298_6 + 0.052_132_701_4).powf(2.4)
        }) as f32
    })
}

/// `turf()` of `scenery.js`: measured grass reflectance.
pub fn turf([r, g, b]: [f64; 3]) -> [f64; 3] {
    let l = r * 0.3 + g * 0.6 + b * 0.1;
    [
        (r + (l - r) * 0.1) * 0.74,
        (g + (l - g) * 0.2) * 0.80,
        (b + (l - b) * 0.12) * 0.84,
    ]
}

pub fn f3(c: [f64; 3]) -> [f32; 3] {
    c.map(|v| v as f32)
}

pub fn v4(c: [f32; 3], w: f64) -> [f32; 4] {
    [c[0], c[1], c[2], w as f32]
}

/// Geometry attributes to the upload layout. `aA`/`aB`/`aC` become the extra
/// streams; a single scalar (`aF`, `aT`) goes to `a.x`.
pub fn mesh_of(g: &Geo) -> Mesh {
    let n = g.count();
    let get = |name: &str| g.attr(name);
    let (pos, nrm, uv, col) = (get("position"), get("normal"), get("uv"), get("color"));
    let (a, b, c) = (get("aA"), get("aB"), get("aC"));
    let scalar = get("aF").or_else(|| get("aT"));
    fn read<const K: usize>(a: Option<&f1_gen::geom::Attr>, i: usize, d: [f32; K]) -> [f32; K] {
        let mut o = d;
        if let Some(a) = a {
            for (k, v) in o.iter_mut().enumerate().take(a.size.min(K)) {
                *v = a.data[i * a.size + k];
            }
        }
        o
    }
    let vertices = (0..n)
        .map(|i| Vertex {
            position: read(pos, i, [0.0; 3]),
            normal: read(nrm, i, [0.0, 1.0, 0.0]),
            uv: read(uv, i, [0.0; 2]),
            color: read(col, i, [1.0; 4]),
        })
        .collect();
    let extra = if a.is_some() || scalar.is_some() {
        (0..n)
            .map(|i| Extra {
                a: read(a.or(scalar), i, [0.0; 4]),
                b: read(b, i, [0.0; 4]),
                c: read(c, i, [0.0; 4]),
            })
            .collect()
    } else {
        Vec::new()
    };
    let indices = match &g.index {
        Some(i) => i.clone(),
        None => (0..n as u32).collect(),
    };
    Mesh {
        vertices,
        extra,
        indices,
    }
}

/// Materials shared by several parts.
pub struct Shared {
    pub vc: MaterialId,
    pub metal: MaterialId,
    pub conc: MaterialId,
    pub dark: MaterialId,
    pub glass: MaterialId,
}

pub struct Builder<'a> {
    pub t: &'a Track,
    pub g: &'a Terrain,
    pub q: Detail,
    pub chunks: Vec<Chunk>,
    pub groups: Vec<InstanceGroup>,
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    pub shared: Shared,
}

/// Shadow flags `(cast, receive)`.
pub const NONE: (bool, bool) = (false, false);
pub const CAST: (bool, bool) = (true, false);
pub const RECEIVE: (bool, bool) = (false, true);
pub const BOTH: (bool, bool) = (true, true);

impl<'a> Builder<'a> {
    pub fn new(t: &'a Track, g: &'a Terrain, q: Detail) -> Self {
        let mut b = Self {
            t,
            g,
            q,
            chunks: Vec::new(),
            groups: Vec::new(),
            materials: Vec::new(),
            textures: Vec::new(),
            shared: Shared {
                vc: MaterialId(0),
                metal: MaterialId(0),
                conc: MaterialId(0),
                dark: MaterialId(0),
                glass: MaterialId(0),
            },
        };
        b.shared = Shared {
            vc: b.std([1.0; 3], 0.78, 0.0),
            metal: b.std(hex("#8d9296"), 0.42, 0.75),
            conc: b.std(hex("#a7a6a1"), 0.9, 0.0),
            dark: b.std(hex("#1a1c1f"), 0.6, 0.0),
            glass: b.std(hex("#0c1418"), 0.06, 0.6),
        };
        b
    }

    pub fn mat(&mut self, m: Material) -> MaterialId {
        self.materials.push(m);
        MaterialId(self.materials.len() - 1)
    }

    pub fn std(&mut self, color: [f32; 3], roughness: f64, metalness: f64) -> MaterialId {
        self.mat(Material {
            color: [color[0], color[1], color[2], 1.0],
            roughness: roughness as f32,
            metalness: metalness as f32,
            ..Default::default()
        })
    }

    /// Standard material with a color map.
    pub fn mapped(&mut self, map: TextureId, roughness: f64, double_sided: bool) -> MaterialId {
        self.mat(Material {
            textures: [Some(map), None, None, None],
            roughness: roughness as f32,
            double_sided,
            ..Default::default()
        })
    }

    pub fn tex(&mut self, t: Texture) -> TextureId {
        self.textures.push(t);
        TextureId(self.textures.len() - 1)
    }

    pub fn tex_id(&self, name: &str) -> TextureId {
        TextureId(
            self.textures
                .iter()
                .position(|t| t.name == name)
                .unwrap_or_else(|| panic!("texture {name}")),
        )
    }

    pub fn add_mesh(
        &mut self,
        label: &'static str,
        mesh: Mesh,
        material: MaterialId,
        transform: DMat4,
        (cast_shadow, receive_shadow): (bool, bool),
    ) {
        if mesh.indices.is_empty() {
            return;
        }
        let bounds = mesh.bounds(&transform);
        self.chunks.push(Chunk {
            label,
            mesh,
            material,
            transform,
            bounds,
            cast_shadow,
            receive_shadow,
            anim: Anim::None,
        });
    }

    pub fn add(
        &mut self,
        label: &'static str,
        g: &Geo,
        material: MaterialId,
        shadow: (bool, bool),
    ) {
        self.add_mesh(label, mesh_of(g), material, DMat4::IDENTITY, shadow);
    }

    pub fn add_at(
        &mut self,
        label: &'static str,
        g: &Geo,
        material: MaterialId,
        transform: DMat4,
        shadow: (bool, bool),
    ) {
        self.add_mesh(label, mesh_of(g), material, transform, shadow);
    }

    /// Merge non-indexed or indexed parts into one chunk.
    pub fn add_merged(
        &mut self,
        label: &'static str,
        parts: Vec<Geo>,
        material: MaterialId,
        shadow: (bool, bool),
    ) {
        if !parts.is_empty() {
            let g = f1_gen::geom::merge(parts);
            self.add(label, &g, material, shadow);
        }
    }

    pub fn group(
        &mut self,
        label: &'static str,
        lods: Vec<Lod>,
        instances: Vec<Instance>,
        shadow: (bool, bool),
    ) {
        if instances.is_empty() {
            return;
        }
        let mut bounds = Aabb::EMPTY;
        let local = lods[0].mesh.bounds(&DMat4::IDENTITY);
        let mut center = DVec3::ZERO;
        for i in &instances {
            center += i.transform.w_axis.truncate();
            for k in 0..8 {
                let p = DVec3::new(
                    if k & 1 == 0 { local.min.x } else { local.max.x },
                    if k & 2 == 0 { local.min.y } else { local.max.y },
                    if k & 4 == 0 { local.min.z } else { local.max.z },
                );
                bounds.add(i.transform.transform_point3(p));
            }
        }
        center /= instances.len() as f64;
        self.groups.push(InstanceGroup {
            label,
            lods,
            instances,
            bounds,
            center,
            cast_shadow: shadow.0,
            receive_shadow: shadow.1,
            anim: Anim::None,
        });
    }

    /// `InstancedMesh` with one level of detail drawn at any distance.
    pub fn instanced(
        &mut self,
        label: &'static str,
        g: &Geo,
        material: MaterialId,
        instances: Vec<Instance>,
        shadow: (bool, bool),
    ) {
        let lod = Lod {
            mesh: mesh_of(g),
            material,
            distance: f32::MAX,
        };
        self.group(label, vec![lod], instances, shadow);
    }

    /// Position on the track verge: `sg * off` sideways, `y` above the ground.
    pub fn frame(&self, i: usize, sg: f64, off: f64, y: f64) -> Frame {
        let t = self.t;
        let b = f64::from(if sg > 0.0 { t.bl[i] } else { t.br[i] });
        let d = sg * off;
        let hb = t.at(i as f64, sg * f1_core::jsmath::min(off, b)).y;
        let (px, pz) = (f64::from(t.px[i]), f64::from(t.pz[i]));
        let (tx, tz) = (f64::from(t.tx[i]), f64::from(t.tz[i]));
        Frame {
            p: DVec3::new(px + tz * d, hb + y, pz - tx * d),
            // -Z is the direction of travel.
            r: prims::yaw(f1_core::jsmath::atan2(-tx, -tz)),
        }
    }

    /// Sample index at distance `s`.
    pub fn at_s(&self, s: f64) -> usize {
        self.t.idx(f1_core::jsmath::round(s / self.t.ds) as i64)
    }
}

#[derive(Clone, Copy)]
pub struct Frame {
    pub p: DVec3,
    pub r: DQuat,
}

impl Frame {
    pub fn matrix(&self) -> DMat4 {
        DMat4::from_rotation_translation(self.r, self.p)
    }
}
