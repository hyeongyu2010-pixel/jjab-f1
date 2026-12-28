//! `grass`: blade instances for the cells around the camera, built on demand.

use f1_core::jsmath::{self, pow};
use f1_core::track::{hash, surf, Track};
use f1_gen::geom::v3;

use crate::builder::*;
use crate::prims;
use crate::types::*;

/// Cells kept on each side of the camera's cell.
pub const REACH: i64 = 4;

/// Track samples per cell (about 14 m).
fn samples(t: &Track) -> usize {
    (jsmath::round(14.0 / t.ds) as usize).max(4)
}

/// The cells wanted for a camera nearest to track sample `i`.
pub fn cells_around(t: &Track, i: usize) -> Vec<usize> {
    let st = samples(t);
    let c = (i / st) as i64;
    let total = (t.n / st) as i64;
    (-REACH..=REACH)
        .map(|k| (c + k).rem_euclid(total) as usize)
        .collect()
}

/// The blades of one cell. `detail.grass` scales their number.
pub fn cell(t: &Track, detail: Detail, k: usize) -> Vec<Instance> {
    let n = t.n;
    let st = samples(t);
    let max = jsmath::round(5200.0 * detail.grass) as usize;
    let kf = k as f64;
    let mut out = Vec::new();
    for j in 0..max {
        let jf = j as f64;
        let fi = (k * st) as f64 + hash(jf * 1.31 + kf) * st as f64;
        let i = fi.floor() as usize % n;
        let left = j % 2 == 1;
        let sg = if left { 1.0 } else { -1.0 };
        let pick = |l: &[f32], r: &[f32]| f64::from(if left { l[i] } else { r[i] });
        let w = pick(&t.wl, &t.wr);
        let b = pick(&t.bl, &t.br);
        let kind = if left { t.tl[i] } else { t.tr[i] };
        let kerb = pick(&t.kerb_l, &t.kerb_r);
        let a = if kerb > 0.3 { 2.7 } else { 0.35 };
        let z = match kind {
            surf::RUNOFF => -1.0,
            surf::GRAVEL => jsmath::min(3.3, b - w),
            _ => b - w,
        };
        let s0 = t.s_signed(i);
        if z - a < 0.3 || (sg == t.pit.side && s0 > t.pit.a - 60.0 && s0 < t.pit.b + 60.0) {
            continue;
        }
        let e = a + pow(hash(jf * 2.7 + kf * 3.0), 1.5) * jsmath::min(13.0, z - a);
        let p = t.at(fi, sg * (w + e));
        let s = 0.7 + hash(jf * 5.1) * 0.9;
        let at = v3(p.x, p.y - 0.012, p.z);
        let h = jsmath::sin(at.x * 12.9 + at.z * 78.2) * 4375.5;
        out.push(Instance {
            transform: prims::trs(
                at,
                prims::yaw(hash(jf) * 6.28),
                v3(s, s * (0.6 + 0.7 * hash(jf * 9.3)), s),
            ),
            color: [1.0; 4],
            param: [(h - h.floor()) as f32, at.x as f32, at.z as f32, 0.0],
        });
    }
    out
}

/// One tuft of five blades.
pub fn tuft() -> Mesh {
    let (mut pos, mut nrm, mut f) = (Vec::new(), Vec::new(), Vec::new());
    for blade in 0..5 {
        let a = f64::from(blade) * 1.256 + 0.4;
        let (s, c) = (jsmath::sin(a), jsmath::cos(a));
        let (x, z) = (c * 0.05, s * 0.05);
        let (w, h) = (0.013, 0.1 + f64::from(blade % 3) * 0.028);
        let (lx, lz) = (c * 0.05, s * 0.05);
        let (px, pz) = (-s * w, c * w);
        for (k, y) in [(-1.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
            prims::push3(
                &mut pos,
                v3(x + px * k + lx * y, y * h, z + pz * k + lz * y),
            );
            prims::push3(&mut nrm, v3(lx * 4.0, 1.0, lz * 4.0));
            f.push(y as f32);
        }
    }
    let mut g = prims::build(pos, nrm, vec![], None);
    g.set("aF", 1, f);
    mesh_of(&g)
}

/// The mesh and material of the tufts.
pub(crate) fn lod(b: &mut Builder) -> Lod {
    let mut user = [[0.0; 4]; 8];
    user[0] = v4(f3(turf(b.t.meta.look.grass)), 0.0);
    let material = b.mat(Material {
        shader: Shader::Grass,
        roughness: 0.9,
        double_sided: true,
        user,
        ..Default::default()
    });
    Lod {
        mesh: tuft(),
        material,
        distance: 62.0,
    }
}
