//! `treeGeo` and `trees`: leaf-card trees instanced per 170 m cell.

use f1_core::circuits::Trees;
use f1_core::jsmath::{self, hypot3, Lcg};
use f1_core::track::hash;
use f1_gen::geom::{unit, v3, DVec3, Geo};

use crate::builder::*;
use crate::canvas;
use crate::prims::{self, cylinder_ex, moved};
use crate::types::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Conifer,
    Broad,
    Scrub,
}

#[derive(Default)]
struct Cards {
    pos: Vec<f32>,
    nrm: Vec<f32>,
    uv: Vec<f32>,
    f: Vec<f32>,
}

impl Cards {
    /// A card at `c` spanned by `ax` and `ay`.
    #[allow(clippy::too_many_arguments)]
    fn quad(
        &mut self,
        c: DVec3,
        ax: DVec3,
        ay: DVec3,
        w: f64,
        h: f64,
        nrm: impl Fn(f64, f64, f64) -> DVec3,
        f: impl Fn(f64, f64, f64) -> f64,
    ) {
        const V: [[f64; 2]; 6] = [
            [-1.0, -1.0],
            [1.0, -1.0],
            [1.0, 1.0],
            [-1.0, -1.0],
            [1.0, 1.0],
            [-1.0, 1.0],
        ];
        for [a, b] in V {
            let p = v3(
                c.x + ax.x * a * w + ay.x * b * h,
                c.y + ax.y * a * w + ay.y * b * h,
                c.z + ax.z * a * w + ay.z * b * h,
            );
            prims::push3(&mut self.pos, p);
            let n = nrm(c.x + ax.x * a * w, c.y + ay.y * b * h, c.z + ax.z * a * w);
            prims::push3(&mut self.nrm, n);
            self.uv
                .extend([((a + 1.0) / 2.0) as f32, ((b + 1.0) / 2.0) as f32]);
            self.f.push(f(p.x, p.y, p.z) as f32);
        }
    }

    /// Bark geometry: `aF = 0`.
    fn wood(&mut self, g: Geo) {
        let g = g.to_non_indexed();
        self.pos.extend_from_slice(g.positions());
        self.nrm
            .extend_from_slice(&g.attr("normal").expect("normal").data);
        self.uv.resize(self.uv.len() + g.count() * 2, 0.0);
        self.f.resize(self.f.len() + g.count(), 0.0);
    }

    fn trunk(&mut self, h: f64, r0: f64, r1: f64, near: bool) {
        let g = cylinder_ex(r1, r0, h, if near { 8 } else { 5 }, 1, true);
        self.wood(moved(g, 0.0, h / 2.0, 0.0));
    }

    fn finish(self) -> Geo {
        let mut g = prims::build(self.pos, self.nrm, self.uv, None);
        g.set("aF", 1, self.f);
        g
    }
}

pub fn tree_geo(kind: Kind, near: bool) -> Geo {
    let mut c = Cards::default();
    let mut rng = Lcg(5);
    let mut r = move || rng.next_f64();
    if kind == Kind::Conifer {
        c.trunk(12.5, 0.26, 0.04, near);
        let lv = if near { 13 } else { 7 };
        for k in 0..lv {
            let t = k as f64 / lv as f64;
            let y = 1.9 + t * 11.2;
            let rad = (1.0 - t) * 3.1 + 0.35;
            let m = if near { 7 } else { 4 };
            for j in 0..m {
                let a = j as f64 / m as f64 * 6.283 + k as f64 * 1.3;
                let (sa, ca) = (jsmath::sin(a), jsmath::cos(a));
                let dx = v3(ca, -0.32 - 0.1 * r(), sa);
                let up = v3(-sa * 0.72, 0.68, ca * 0.72);
                c.quad(
                    v3(ca * rad * 0.52, y - rad * 0.16, sa * rad * 0.52),
                    dx,
                    up,
                    rad * 0.56,
                    rad * 0.4 + 0.28,
                    |x, _, z| unit(v3(x * 0.9, 0.55, z * 0.9)),
                    |x, _, z| 0.56 + 0.44 * jsmath::min(1.0, jsmath::hypot(x, z) / (rad * 0.95)),
                );
            }
        }
        return c.finish();
    }
    let sc = if kind == Kind::Scrub { 0.34 } else { 1.0 };
    let h = 8.6 * sc;
    c.trunk(h * 0.55, 0.3 * sc + 0.02, 0.12 * sc, near);
    if near && sc == 1.0 {
        for k in 0..4 {
            let mut g = moved(cylinder_ex(0.05, 0.12, 3.4, 5, 1, true), 0.0, 1.7, 0.0);
            g.rotate_z(0.75);
            g.rotate_y(k as f64 * 1.7);
            g.translate(0.0, 3.1, 0.0);
            c.wood(g);
        }
    }
    // Clumps: offset (fraction of height) and radius.
    const CLUMPS: [[f64; 4]; 6] = [
        [0.0, 0.72, 0.0, 1.0],
        [0.32, 0.58, 0.1, 0.74],
        [-0.3, 0.6, 0.16, 0.72],
        [0.04, 0.57, -0.34, 0.74],
        [-0.08, 0.9, 0.02, 0.66],
        [0.12, 0.6, 0.34, 0.66],
    ];
    let m = if near { 170 } else { 34 };
    for k in 0..m {
        let b = CLUMPS[k % CLUMPS.len()];
        let a = r() * 6.283;
        let z = r() * 2.0 - 1.0;
        let q = (1.0 - z * z).sqrt();
        let rad = 2.75 * sc * b[3];
        let dir = v3(jsmath::cos(a) * q, z * 0.82, jsmath::sin(a) * q);
        let centre = v3(
            b[0] * h * 0.62 + dir.x * rad * 0.82,
            b[1] * h + dir.y * rad * 0.8,
            b[2] * h * 0.62 + dir.z * rad * 0.82,
        );
        let (x, y, z) = (r() - 0.5, (r() - 0.5) * 0.7, r() - 0.5);
        let ax = unit(v3(x, y, z));
        let ay = unit(ax.cross(dir));
        let size = (if near { 0.98 } else { 1.85 }) * sc * (0.7 + r() * 0.65);
        let (x, y, z) = (r() - 0.5, r() * 0.4, r() - 0.5);
        let jitter = v3(x, y, z) * 0.7;
        c.quad(
            centre,
            ax,
            if ay.length_squared() < 0.1 {
                DVec3::Y
            } else {
                ay
            },
            size,
            size,
            |x, y, z| unit(unit(v3(x / 3.6, (y - h * 0.55) / 4.0 + 0.22, z / 3.6)) + jitter),
            |x, y, z| {
                let e = hypot3(x / (h * 0.52), (y - h * 0.68) / (h * 0.36), z / (h * 0.52));
                let outer = jsmath::min(1.0, jsmath::max(0.0, e - 0.25) / 0.75);
                let top = jsmath::min(1.0, jsmath::max(0.0, (y - h * 0.3) / (h * 0.5)));
                0.56 + 0.44 * outer * (0.72 + 0.28 * top)
            },
        );
    }
    c.finish()
}

/// Mesh and material for both levels of one kind.
struct Species {
    kind: Kind,
    lods: Vec<Lod>,
}

pub fn trees(b: &mut Builder) {
    let kinds = match b.t.meta.look.trees {
        Trees::Conifer => [Kind::Conifer, Kind::Conifer, Kind::Broad],
        Trees::Broad => [Kind::Broad, Kind::Broad, Kind::Conifer],
        Trees::Scrub => [Kind::Scrub, Kind::Scrub, Kind::Broad],
        Trees::Cactus => [Kind::Scrub; 3],
    };
    let mut species: Vec<Species> = Vec::new();
    for k in kinds {
        if species.iter().any(|s| s.kind == k) {
            continue;
        }
        let name = match k {
            Kind::Conifer => "leaf_conifer",
            Kind::Broad => "leaf_broad",
            Kind::Scrub => "leaf_scrub",
        };
        let tex = b.tex(canvas::leaves(name, k == Kind::Conifer));
        let material = b.mat(Material {
            shader: Shader::Leaf,
            textures: [Some(tex), None, None, None],
            roughness: 0.86,
            blend: Blend::Mask,
            alpha_cutoff: 0.42,
            double_sided: true,
            ..Default::default()
        });
        let lod = |near: bool, distance: f64| Lod {
            mesh: mesh_of(&tree_geo(k, near)),
            material,
            distance: distance as f32,
        };
        species.push(Species {
            kind: k,
            lods: vec![
                lod(true, b.q.tree_near + 110.0),
                lod(false, 2400.0 * b.q.far + 110.0),
            ],
        });
    }

    let tr = &b.g.trees;
    let gate = b.t.gate.map(|g| [b.t.px[g.at], b.t.pz[g.at]]);
    let near_gate = |g: [f32; 2], x: f32, z: f32| (g[0] - x).hypot(g[1] - z) < 280.0;
    let dens = jsmath::min(1.0, b.q.trees);
    const CELL: f64 = 170.0;
    // Insertion ordered, as the original's `Map`.
    type Cell = (Kind, i64, i64);
    let mut cells: Vec<(Cell, Vec<usize>)> = Vec::new();
    let mut index = std::collections::HashMap::new();
    for i in (0..tr.len()).step_by(6) {
        if hash(i as f64 * 0.713) > dens {
            continue;
        }
        let mut kind = kinds[((f64::from(tr[i + 4]) * 3.0).floor() as usize).min(2)];
        // Conifer cards do not stand up to a close look from the access road.
        if kind == Kind::Conifer && gate.is_some_and(|g| near_gate(g, tr[i], tr[i + 2])) {
            kind = Kind::Broad;
        }
        let key = (
            kind,
            (f64::from(tr[i]) / CELL).floor() as i64,
            (f64::from(tr[i + 2]) / CELL).floor() as i64,
        );
        let at = *index.entry(key).or_insert_with(|| {
            cells.push((key, Vec::new()));
            cells.len() - 1
        });
        cells[at].1.push(i);
    }
    for ((kind, ..), list) in cells {
        let instances = list
            .iter()
            .map(|&i| {
                let v = |k: usize| f64::from(tr[i + k]);
                let s = v(3) * if kind == Kind::Conifer { 1.15 } else { 1.0 };
                let h = jsmath::sin(v(0) * 12.98 + v(2) * 78.23) * 43758.5;
                Instance {
                    transform: prims::trs(
                        v3(v(0), v(1), v(2)),
                        prims::yaw(v(5)),
                        v3(s, s * (0.9 + 0.25 * hash(i as f64)), s),
                    ),
                    color: [1.0; 4],
                    param: [(h - h.floor()) as f32, tr[i], tr[i + 2], 0.0],
                }
            })
            .collect();
        let lods = species
            .iter()
            .find(|s| s.kind == kind)
            .map(|s| s.lods.clone())
            .expect("species");
        b.group("trees", lods, instances, RECEIVE);
    }
}
