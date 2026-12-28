//! The racing driver (`human.js`): SDF head and hair, eyes and lids, skinned
//! suit, the suit texture, and the per-frame pose.
//!
//! Head, eyes and lids are in head space: attach them to the [`Bone::Head`]
//! joint offset by [`HOLD`] (the helmet additionally by [`HELMET_AT`]).

use std::f64::consts::PI;

use f1_core::ped::{stride_len, Ped, PedState};
use f1_core::people::Face;

use crate::carmodel::{helmet, zone};
use crate::geom::{merge, samp, sphere, surface_nets, v3, DMat4, DQuat, DVec3, Geo};
use crate::paint::{Canvas, Color, Image, TextAlign, TextBaseline};

pub const SKINS: [&str; 6] = [
    "#f3cdb4", "#e6b38f", "#dfae88", "#b67b52", "#8a5636", "#5b3622",
];
pub const HAIRC: [&str; 7] = [
    "#0d0b0b", "#3a2214", "#6b4a2a", "#a5794a", "#d9bb84", "#93391a", "#7d8085",
];
pub const EYEC: [&str; 5] = ["#2b1a10", "#5a3a1c", "#4d6b45", "#4b7396", "#6d7478"];
pub const HAIRS: [&str; 5] = ["짧은 머리", "단정한 머리", "넘긴 머리", "곱슬머리", "삭발"];
pub const FACE0: Face = Face {
    skin: 1,
    hair: 1,
    hc: 0,
    eye: 0,
    jaw: 0.5,
    nose: 0.5,
    cheek: 0.5,
    brow: 0.5,
    beard: 0.0,
};

/// Offset of the head meshes from the head joint.
pub const HOLD: [f64; 3] = [0.0, -0.012, -0.004];
/// Offset of the helmet inside [`HOLD`].
pub const HELMET_AT: [f64; 3] = [0.0, 0.112, -0.002];

fn clamp(v: f64, a: f64, b: f64) -> f64 {
    v.max(a).min(b)
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let x = clamp((x - a) / (b - a), 0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn hy(a: f64, b: f64, c: f64) -> f64 {
    (a * a + b * b + c * c).sqrt()
}

// ---------------------------------------------------------------- head

fn smin(a: f64, b: f64, k: f64) -> f64 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

fn smax(a: f64, b: f64, k: f64) -> f64 {
    -smin(-a, -b, k)
}

/// Approximate distance to an ellipsoid at `c` with radii `r`.
fn ell(x: f64, y: f64, z: f64, c: [f64; 3], r: [f64; 3]) -> f64 {
    let (u, v, w) = ((x - c[0]) / r[0], (y - c[1]) / r[1], (z - c[2]) / r[2]);
    let k0 = hy(u, v, w);
    let k1 = hy(u / r[0], v / r[1], w / r[2]);
    k0 * (k0 - 1.0) / (k1 + 1e-9)
}

/// Distance to a capsule from `a` to `b` with radius `r1` to `r2`.
fn cap(p: [f64; 3], a: [f64; 3], b: [f64; 3], r1: f64, r2: f64) -> f64 {
    let (px, py, pz) = (p[0] - a[0], p[1] - a[1], p[2] - a[2]);
    let (dx, dy, dz) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
    let t = clamp(
        (px * dx + py * dy + pz * dz) / (dx * dx + dy * dy + dz * dz),
        0.0,
        1.0,
    );
    hy(px - dx * t, py - dy * t, pz - dz * t) - (r1 + (r2 - r1) * t)
}

fn head_sdf(f: &Face) -> impl Fn(f64, f64, f64) -> f64 {
    let (j, n, ch, br) = (f.jaw - 0.5, f.nose - 0.5, f.cheek - 0.5, f.brow - 0.5);
    move |x, y, z| {
        let ax = x.abs();
        let p = [x, y, z];
        let q = [ax, y, z];
        let mut d = ell(x, y, z, [0.0, 0.151, 0.02], [0.0762, 0.084, 0.094]);
        d = smin(
            d,
            ell(
                x,
                y,
                z,
                [0.0, 0.092, -0.018],
                [0.0645 + ch * 0.006, 0.082, 0.066],
            ),
            0.03,
        );
        d = smin(
            d,
            ell(
                ax,
                y,
                z,
                [0.019, 0.040, -0.021],
                [0.0365 + j * 0.016, 0.031 + j * 0.006, 0.05],
            ),
            0.028,
        );
        d = smin(
            d,
            ell(
                x,
                y,
                z,
                [0.0, 0.0145 - j * 0.004, -0.0665 - j * 0.003],
                [0.0225 + j * 0.008, 0.0155, 0.0165],
            ),
            0.022,
        );
        let r = 0.0088 + br * 0.003;
        d = smin(
            d,
            cap(q, [0.008, 0.1175, -0.0795], [0.037, 0.1165, -0.0665], r, r),
            0.014,
        );
        d = smin(
            d,
            ell(
                ax,
                y,
                z,
                [0.0435, 0.083, -0.0545],
                [0.0185 + ch * 0.006, 0.0135, 0.0195 + ch * 0.005],
            ),
            0.022,
        );
        d = smax(
            d,
            -ell(
                ax,
                y,
                z,
                [0.0315, 0.0995, -0.0962],
                [0.0185, 0.0118, 0.0205],
            ),
            0.012,
        );
        d = smin(d, hy(ax - 0.0318, y - 0.0988, z + 0.0676) - 0.0114, 0.007);
        d = smin(
            d,
            ell(x, y, z, [0.0, 0.047, -0.0655], [0.03, 0.021, 0.0185]),
            0.018,
        );
        let nl = n * 0.008;
        d = smin(
            d,
            cap(
                p,
                [0.0, 0.1135, -0.0815],
                [0.0, 0.0800, -0.1000 - nl],
                0.0060,
                0.0084,
            ),
            0.013,
        );
        d = smin(
            d,
            ell(
                x,
                y,
                z,
                [0.0, 0.0762, -0.1022 - nl],
                [0.0098 + n * 0.003, 0.0082, 0.0092],
            ),
            0.009,
        );
        d = smin(
            d,
            ell(
                ax,
                y,
                z,
                [0.0116 + n * 0.003, 0.0742, -0.0920 - nl * 0.5],
                [0.0060, 0.0070, 0.0098],
            ),
            0.0085,
        );
        d = smax(
            d,
            -ell(
                ax,
                y,
                z,
                [0.0064, 0.0668, -0.0965 - nl * 0.6],
                [0.0030, 0.0030, 0.0055],
            ),
            0.003,
        );
        let lx = ax.min(0.0235);
        let cv = lx * lx * 14.0;
        d = smin(
            d,
            cap(
                q,
                [0.006, 0.0502, -0.0848],
                [0.0245, 0.0463, -0.0745],
                0.0036,
                0.002,
            ),
            0.0045,
        );
        d = smin(
            d,
            cap(
                q,
                [0.0, 0.0408, -0.0838],
                [0.021, 0.0438, -0.0755],
                0.0046,
                0.0026,
            ),
            0.0048,
        );
        d = smax(
            d,
            -(hy(
                (ax - 0.0245).max(0.0),
                y - (0.0458 + cv * 0.02),
                (z + 0.0885) * 0.35,
            ) - 0.0009),
            0.002,
        );
        d = smax(
            d,
            -ell(x, y, z, [0.0, 0.0565, -0.0872], [0.0028, 0.0055, 0.0035]),
            0.005,
        );
        d = smin(
            d,
            cap(p, [0.0, -0.1, 0.034], [0.0, 0.045, 0.016], 0.0475, 0.0455),
            0.022,
        );
        // ear
        if ax > 0.055 && y > 0.04 && y < 0.145 {
            let (yy, zz) = (y - 0.0935, z - 0.0135);
            let (c1, s1) = (0.966, 0.259);
            let (ey, e0) = (yy * c1 - zz * s1, yy * s1 + zz * c1);
            let x0 = ax - 0.0745;
            let (c2, s2) = (0.94, 0.34);
            let ex = x0 * c2 - e0 * s2;
            let ez = (x0 * s2 + e0 * c2) * (1.0 + 0.5 * smooth(-0.004, -0.03, ey));
            let el = |c: [f64; 3], r: [f64; 3]| ell(ex, ey, ez, c, r);
            let mut e = el([0.0; 3], [0.0062, 0.031, 0.0165]);
            e = smax(
                e,
                -el([0.0068, 0.0035, -0.0002], [0.0050, 0.0235, 0.0118]),
                0.0022,
            );
            e = smin(
                e,
                cap(
                    [ex, ey, ez],
                    [0.0008, 0.017, 0.0015],
                    [0.0008, -0.012, 0.0045],
                    0.0024,
                    0.0030,
                ),
                0.0025,
            );
            e = smax(
                e,
                -el([0.0045, -0.0035, -0.0045], [0.0058, 0.0085, 0.0058]),
                0.002,
            );
            e = smin(
                e,
                el([0.0010, -0.0045, -0.0128], [0.0032, 0.0052, 0.0034]),
                0.003,
            );
            d = smin(d, e, 0.005);
        }
        d
    }
}

fn hash3(a: f64, b: f64, c: f64) -> f64 {
    let s = (a * 12.99 + b * 78.2 + c * 37.7).sin() * 43758.5;
    s - s.floor()
}

fn noise(x: f64, y: f64, z: f64) -> f64 {
    let (i, j, k) = (x.floor(), y.floor(), z.floor());
    let (u, v, w) = (x - i, y - j, z - k);
    let mut r = 0.0;
    for a in 0..2 {
        for b in 0..2 {
            for c in 0..2 {
                r += hash3(i + f64::from(a), j + f64::from(b), k + f64::from(c))
                    * if a == 1 { u } else { 1.0 - u }
                    * if b == 1 { v } else { 1.0 - v }
                    * if c == 1 { w } else { 1.0 - w };
            }
        }
    }
    r
}

fn hair_sdf(f: &Face) -> impl Fn(f64, f64, f64) -> f64 {
    let st = f.hair;
    let thick = [0.0035, 0.0064, 0.0104, 0.0135, 0.0][usize::from(st.min(4))];
    move |x, y, z| {
        let ax = x.abs();
        let mut t = thick;
        let mut n = 0.0;
        if st == 1 {
            t += 0.0105 * smooth(0.165, 0.225, y)
                + 0.006 * smooth(0.02, -0.085, z) * smooth(0.16, 0.2, y);
            n = (noise(x * 150.0 + z * 60.0, y * 50.0, z * 45.0) - 0.5) * 0.0085;
        }
        if st == 2 {
            t += 0.019 * smooth(0.165, 0.225, y) * smooth(0.07, -0.06, z) + 0.003;
            n = (noise(x * 190.0 + z * 30.0, y * 40.0, z * 26.0) - 0.5) * 0.0105;
        }
        if st == 3 {
            n = (noise(x * 95.0, y * 95.0, z * 95.0) - 0.5) * 0.024;
        }
        if st == 0 {
            n = (noise(x * 400.0, y * 400.0, z * 400.0) - 0.5) * 0.0016;
        }
        let tp = 1.0 - 0.55 * smooth(0.14, 0.085, y) * if st < 3 { 1.0 } else { 0.7 };
        let d = ell(x, y, z, [0.0, 0.152, 0.02], [0.0745, 0.083, 0.094]) - t * tp - n;
        let mut line = if z < -0.03 {
            0.172 - 0.012 * smooth(0.02, 0.05, ax) - ax * 0.28 + (z + 0.03) * -0.02
        } else if z < 0.012 {
            0.172 - (z + 0.03) / 0.042 * 0.072 - 0.02 * smooth(0.05, 0.07, ax)
        } else {
            0.092 - (z - 0.012) * 0.52
        };
        line += (noise(x * 300.0, y * 300.0, z * 300.0) - 0.5) * 0.004;
        let r = smax(d, line - y, 0.006);
        let ear = ell(ax, y, z, [0.079, 0.09, 0.012], [0.016, 0.034, 0.022]);
        smax(r, -ear, 0.004)
    }
}

/// The head mesh of a face, finer for close views.
pub fn head_geo(f: &Face, fine: bool) -> Geo {
    let h = if fine { 0.0026 } else { 0.0042 };
    surface_nets(head_sdf(f), [-0.1, -0.1, -0.13, 0.1, 0.245, 0.13], h)
}

/// The hair mesh, or `None` for a shaved head.
pub fn hair_geo(f: &Face, fine: bool) -> Option<Geo> {
    let h = if fine { 0.0028 } else { 0.0046 };
    (f.hair != 4).then(|| surface_nets(hair_sdf(f), [-0.115, 0.02, -0.13, 0.115, 0.285, 0.15], h))
}

/// Both eyeballs; `aZ` 20 is the left eye and 21 the right.
pub fn eye_geo() -> Geo {
    let eyes = [-1.0, 1.0].map(|s| {
        let mut e = sphere(0.0122, 28, 20);
        e.rotate_x(-PI / 2.0).translate(s * 0.0318, 0.0988, -0.0676);
        zone(e, if s > 0.0 { 21 } else { 20 })
    });
    merge(eyes)
}

/// The upper or lower eyelids; `aZ` runs from 23/24 at the edge to +0.4.
pub fn lid_geo(up: bool) -> Geo {
    let lids = [-1.0, 1.0].map(|s| {
        let (n, m) = (22usize, 10usize);
        let mut p = Vec::new();
        let mut w = Vec::new();
        let mut index = Vec::new();
        for i in 0..=m {
            for j in 0..=n {
                let u = (j as f64 / n as f64 - 0.5) * 2.5;
                let c = (u / 1.25 * 1.57).cos();
                let e = if up {
                    0.37 * c - 0.07
                } else {
                    -0.31 * c - 0.06
                };
                let t = i as f64 / m as f64;
                let a = if up {
                    e + t * (1.35 - e)
                } else {
                    e - t * (1.2 + e)
                };
                let r = 0.0132 + 0.0006 * (1.0 - t);
                p.extend([
                    (s * 0.0318 + u.sin() * a.cos() * r) as f32,
                    (0.0988 + a.sin() * r) as f32,
                    (-0.0676 - u.cos() * a.cos() * r) as f32,
                ]);
                w.push(((if up { 23.0 } else { 24.0 }) + 0.4 * t) as f32);
            }
        }
        for i in 0..m {
            for j in 0..n {
                let a = (i * (n + 1) + j) as u32;
                let r = n as u32 + 1;
                if up {
                    index.extend([a, a + r, a + 1, a + 1, a + r, a + r + 1]);
                } else {
                    index.extend([a, a + 1, a + r, a + 1, a + r + 1, a + r]);
                }
            }
        }
        let mut g = Geo::from_positions(p);
        g.set("aZ", 1, w);
        g.index = Some(index);
        g.compute_vertex_normals();
        if g.normal((m >> 1) * (n + 1) + (n >> 1)).z > 0.0 {
            for v in &mut g.attr_mut("normal").expect("normal").data {
                *v = -*v;
            }
        }
        g.to_non_indexed()
    });
    merge(lids)
}

// ---------------------------------------------------------------- skeleton

/// The joints, in `skinIndex` order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bone {
    Hips,
    Spine,
    Chest,
    Neck,
    Head,
    UaL,
    FaL,
    HaL,
    UaR,
    FaR,
    HaR,
    ThL,
    ShL,
    FtL,
    ThR,
    ShR,
    FtR,
}
use Bone::*;

pub const BONES: usize = 17;

/// Rest position of every joint.
pub const JOINTS: [[f64; 3]; BONES] = [
    [0.0, 0.97, 0.0],
    [0.0, 1.09, 0.005],
    [0.0, 1.26, 0.012],
    [0.0, 1.475, 0.02],
    [0.0, 1.555, 0.015],
    [-0.178, 1.425, 0.015],
    [-0.232, 1.15, 0.02],
    [-0.262, 0.9, 0.0],
    [0.178, 1.425, 0.015],
    [0.232, 1.15, 0.02],
    [0.262, 0.9, 0.0],
    [-0.09, 0.935, 0.0],
    [-0.1, 0.505, -0.004],
    [-0.105, 0.085, 0.01],
    [0.09, 0.935, 0.0],
    [0.1, 0.505, -0.004],
    [0.105, 0.085, 0.01],
];

/// Parent joint indices.
pub const PARENTS: [Option<usize>; BONES] = [
    None,
    Some(0),
    Some(1),
    Some(2),
    Some(3),
    Some(2),
    Some(5),
    Some(6),
    Some(2),
    Some(8),
    Some(9),
    Some(0),
    Some(11),
    Some(12),
    Some(0),
    Some(14),
    Some(15),
];

/// The bones of one side of the body.
struct Side {
    k: f64,
    ua: Bone,
    fa: Bone,
    ha: Bone,
    th: Bone,
    sh: Bone,
    ft: Bone,
}

const SIDES: [Side; 2] = [
    Side {
        k: -1.0,
        ua: UaL,
        fa: FaL,
        ha: HaL,
        th: ThL,
        sh: ShL,
        ft: FtL,
    },
    Side {
        k: 1.0,
        ua: UaR,
        fa: FaR,
        ha: HaR,
        th: ThR,
        sh: ShR,
        ft: FtR,
    },
];

// ---------------------------------------------------------------- suit

type Weights = Vec<(Bone, f64)>;

fn mix2(a: Bone, b: Bone, t: f64) -> Weights {
    if t <= 0.001 {
        vec![(a, 1.0)]
    } else if t >= 0.999 {
        vec![(b, 1.0)]
    } else {
        vec![(a, 1.0 - t), (b, t)]
    }
}

struct Tube<'a> {
    /// Sections `[x, y, z, radius a, radius b, exponent]`.
    sections: &'a [[f64; 6]],
    rings: usize,
    around: usize,
    axes: [DVec3; 2],
    zone: u8,
    caps: [bool; 2],
}

fn skin_tube(t: Tube<'_>, weights: impl Fn(DVec3, f64) -> Weights) -> Geo {
    let Tube {
        sections,
        rings: m,
        around: n,
        axes,
        zone,
        caps,
    } = t;
    let mut p: Vec<DVec3> = Vec::new();
    let mut w: Vec<Weights> = Vec::new();
    let mut index: Vec<u32> = Vec::new();
    for i in 0..=m {
        let s = samp(sections, i as f64 / m as f64);
        let c = v3(s[0], s[1], s[2]);
        for k in 0..n {
            let a = k as f64 / n as f64 * 6.28318;
            let (sn, q) = (a.sin(), a.cos());
            let e = 2.0 / s[5];
            let x = crate::geom::sign(sn) * sn.abs().powf(e);
            let z = -crate::geom::sign(q) * q.abs().powf(e);
            let v = c + axes[0] * (x * s[3]) + axes[1] * (z * s[4]);
            p.push(v);
            w.push(weights(v, i as f64 / m as f64));
        }
    }
    let nu = n as u32;
    for i in 0..m as u32 {
        for k in 0..nu {
            let a = i * nu + k;
            let b = i * nu + (k + 1) % nu;
            index.extend([a, b, a + nu, b, b + nu, a + nu]);
        }
    }
    for (e, _) in caps.iter().enumerate().filter(|c| *c.1) {
        let o = if e == 1 { m * n } else { 0 };
        let c = p[o..o + n].iter().fold(DVec3::ZERO, |a, &b| a + b) * (1.0 / n as f64);
        let id = p.len() as u32;
        p.push(c);
        w.push(w[o].clone());
        for k in 0..nu {
            let (a, b) = (o as u32 + k, o as u32 + (k + 1) % nu);
            if e == 1 {
                index.extend([id, a, b]);
            } else {
                index.extend([id, b, a]);
            }
        }
    }
    let mid = samp(sections, 0.5);
    let c = v3(mid[0], mid[1], mid[2]);
    let volume: f64 = index
        .chunks(3)
        .map(|t| {
            let [a, b, d] = [t[0], t[1], t[2]].map(|i| p[i as usize] - c);
            a.dot(b.cross(d))
        })
        .sum();
    if volume < 0.0 {
        for t in index.chunks_mut(3) {
            t.swap(0, 1);
        }
    }
    let flat: Vec<f32> = p
        .iter()
        .flat_map(|v| [v.x as f32, v.y as f32, v.z as f32])
        .collect();
    let mut g = Geo::from_positions(flat);
    g.index = Some(index);
    g.compute_vertex_normals();
    let mut joints = vec![0.0f32; p.len() * 4];
    let mut amounts = vec![0.0f32; p.len() * 4];
    for (i, list) in w.iter().enumerate() {
        for (k, &(b, v)) in list.iter().take(4).enumerate() {
            joints[i * 4 + k] = f32::from(b as u8);
            amounts[i * 4 + k] = v as f32;
        }
    }
    g.set("skinIndex", 4, joints);
    g.set("skinWeight", 4, amounts);
    g.fill("aZ", f32::from(zone));
    g
}

fn torso_weights(p: DVec3, _: f64) -> Weights {
    let (y, ax) = (p.y, p.x.abs());
    let side = &SIDES[usize::from(p.x >= 0.0)];
    let mut w = if y < 1.02 {
        mix2(Hips, Spine, smooth(0.97, 1.08, y))
    } else if y < 1.2 {
        mix2(Spine, Chest, smooth(1.1, 1.24, y))
    } else {
        mix2(Chest, Neck, smooth(1.46, 1.52, y))
    };
    if y < 0.96 {
        let t = smooth(0.95, 0.84, y) * smooth(0.0, 0.05, ax);
        w = vec![(Hips, 1.0 - t), (side.th, t)];
    }
    let sh = smooth(0.125, 0.185, ax) * smooth(1.27, 1.36, y) * (1.0 - smooth(1.5, 1.53, y));
    if sh > 0.0 {
        for e in &mut w {
            e.1 *= 1.0 - sh * 0.62;
        }
        w.push((side.ua, sh * 0.62));
    }
    w
}

/// The suit and gloves, shared by every driver. Attributes: `position`,
/// `normal`, `skinIndex` (see [`Bone`]), `skinWeight`, `aZ`.
pub fn body_geo() -> Geo {
    let mut g = Vec::new();
    let ax = [DVec3::X, DVec3::Z];
    let tube = |sections: &[[f64; 6]],
                rings: usize,
                around: usize,
                axes: [DVec3; 2],
                zone: u8,
                caps: [bool; 2],
                w: &dyn Fn(DVec3, f64) -> Weights| {
        skin_tube(
            Tube {
                sections,
                rings,
                around,
                axes,
                zone,
                caps,
            },
            w,
        )
    };
    let open = [false, false];
    g.push(tube(
        &[
            [0.0, 0.835, 0.0, 0.118, 0.098, 2.4],
            [0.0, 0.88, 0.004, 0.152, 0.118, 2.5],
            [0.0, 0.95, 0.008, 0.163, 0.122, 2.6],
            [0.0, 1.03, 0.004, 0.149, 0.108, 2.6],
            [0.0, 1.1, 0.002, 0.144, 0.102, 2.6],
            [0.0, 1.2, 0.0, 0.158, 0.112, 2.7],
            [0.0, 1.3, 0.002, 0.176, 0.124, 2.7],
            [0.0, 1.38, 0.008, 0.187, 0.12, 2.6],
            [0.0, 1.43, 0.014, 0.175, 0.1, 2.4],
            [0.0, 1.465, 0.02, 0.12, 0.078, 2.2],
            [0.0, 1.49, 0.022, 0.075, 0.068, 2.0],
            [0.0, 1.53, 0.02, 0.066, 0.066, 2.0],
        ],
        58,
        48,
        ax,
        0,
        open,
        &torso_weights,
    ));
    // collar
    g.push(tube(
        &[
            [0.0, 1.468, 0.022, 0.078, 0.076, 2.0],
            [0.0, 1.5, 0.02, 0.0735, 0.0735, 2.0],
            [0.0, 1.535, 0.018, 0.0715, 0.072, 2.0],
            [0.0, 1.538, 0.018, 0.066, 0.066, 2.0],
        ],
        6,
        36,
        ax,
        2,
        open,
        &|_, _| vec![(Neck, 0.7), (Chest, 0.3)],
    ));
    // belt
    g.push(tube(
        &[
            [0.0, 1.035, 0.004, 0.1535, 0.1125, 2.6],
            [0.0, 1.045, 0.004, 0.1555, 0.1145, 2.6],
            [0.0, 1.078, 0.002, 0.1545, 0.1125, 2.6],
            [0.0, 1.085, 0.002, 0.15, 0.108, 2.6],
        ],
        5,
        44,
        ax,
        3,
        open,
        &|_, _| vec![(Spine, 0.6), (Hips, 0.4)],
    ));
    for side in &SIDES {
        let Side {
            k,
            ua,
            fa,
            ha,
            th,
            sh,
            ft,
        } = *side;
        let joint = |b: Bone| DVec3::from_array(JOINTS[b as usize]);
        let (a, e, h) = (joint(ua), joint(fa), joint(ha));
        let at = |t: f64| {
            if t < 0.5 {
                a.lerp(e, t * 2.0)
            } else {
                e.lerp(h, (t - 0.5) * 2.0)
            }
        };
        let d = (e - a).normalize();
        let nx = (DVec3::X - d * d.x).normalize();
        let nz = DVec3::Z;
        let sections: Vec<[f64; 6]> = [
            [-0.17, 0.01, 0.012],
            [-0.13, 0.03, 0.036],
            [-0.08, 0.048, 0.057],
            [-0.03, 0.058, 0.067],
            [0.03, 0.062, 0.07],
            [0.1, 0.063, 0.069],
            [0.25, 0.0595, 0.0635],
            [0.42, 0.0555, 0.058],
            [0.5, 0.053, 0.057],
            [0.6, 0.0545, 0.057],
            [0.75, 0.049, 0.051],
            [0.9, 0.0415, 0.043],
            [1.0, 0.038, 0.039],
        ]
        .iter()
        .map(|&[t, x, z]| {
            let p = if t < 0.0 {
                a + v3(-k * -t * 0.22, 0.25 * -t * (1.15 + t), 0.0)
            } else {
                at(t)
            };
            [p.x, p.y, p.z, x, z, 2.15]
        })
        .collect();
        g.push(tube(
            &sections,
            44,
            26,
            [nx, nz],
            0,
            [true, false],
            &|p, _| {
                let y = p.y;
                if y > e.y + 0.06 {
                    let t = smooth(a.y + 0.06, a.y - 0.07, y) * 0.6 + 0.4;
                    let c = 1.0 - smooth(0.12, 0.185, p.x.abs());
                    return vec![
                        (ua, 1.0 - c * 0.6 - (1.0 - t) * 0.3),
                        (Chest, c * 0.6 + (1.0 - t) * 0.3),
                    ];
                }
                let t = smooth(e.y + 0.055, e.y - 0.055, y);
                if y > h.y + 0.04 {
                    return mix2(ua, fa, t);
                }
                mix2(fa, ha, smooth(h.y + 0.03, h.y - 0.01, y))
            },
        ));
        // glove: cuff, palm, fingers, thumb
        let flat = [DVec3::X, nz];
        let hand = move |_: DVec3, _: f64| vec![(ha, 1.0)];
        g.push(tube(
            &[
                [h.x - k * 0.008, h.y + 0.075, 0.003, 0.0455, 0.047, 2.2],
                [h.x, h.y + 0.02, 0.0, 0.042, 0.043, 2.2],
                [h.x + k * 0.002, h.y - 0.005, 0.0, 0.033, 0.037, 2.2],
            ],
            8,
            22,
            flat,
            4,
            open,
            &|p, _| mix2(fa, ha, smooth(h.y + 0.03, h.y - 0.005, p.y)),
        ));
        g.push(tube(
            &[
                [h.x, h.y + 0.005, 0.0, 0.028, 0.035, 2.4],
                [h.x + k * 0.003, h.y - 0.035, -0.004, 0.0205, 0.0425, 2.8],
                [h.x + k * 0.004, h.y - 0.085, -0.004, 0.0175, 0.0435, 3.0],
                [h.x + k * 0.002, h.y - 0.102, -0.004, 0.013, 0.038, 2.6],
            ],
            12,
            22,
            flat,
            4,
            [false, true],
            &hand,
        ));
        for f in 0..4 {
            let z = -0.034 + f as f64 * 0.0205;
            let l = [0.068, 0.078, 0.074, 0.058][f];
            let (x0, y0) = (h.x + k * 0.003, h.y - 0.088);
            g.push(tube(
                &[
                    [x0, y0, z, 0.0108, 0.0106, 2.0],
                    [x0 - k * 0.004, y0 - l * 0.4, z * 1.02, 0.0102, 0.01, 2.0],
                    [x0 - k * 0.013, y0 - l * 0.75, z * 1.02, 0.0094, 0.0092, 2.0],
                    [x0 - k * 0.024, y0 - l * 0.97, z, 0.0078, 0.0078, 2.0],
                ],
                8,
                9,
                flat,
                4,
                [false, true],
                &hand,
            ));
        }
        g.push(tube(
            &[
                [h.x, h.y - 0.022, -0.03, 0.013, 0.0135, 2.0],
                [h.x - k * 0.006, h.y - 0.05, -0.054, 0.0125, 0.0125, 2.0],
                [h.x - k * 0.014, h.y - 0.082, -0.062, 0.0105, 0.0105, 2.0],
                [h.x - k * 0.018, h.y - 0.096, -0.062, 0.0075, 0.0075, 2.0],
            ],
            8,
            10,
            flat,
            4,
            [false, true],
            &hand,
        ));
        // leg
        g.push(tube(
            &[
                [k * 0.072, 0.915, 0.006, 0.083, 0.104, 2.3],
                [k * 0.085, 0.84, 0.004, 0.0875, 0.1, 2.2],
                [k * 0.092, 0.72, 0.0, 0.08, 0.088, 2.15],
                [k * 0.097, 0.6, -0.004, 0.068, 0.073, 2.1],
                [k * 0.1, 0.51, -0.006, 0.06, 0.066, 2.15],
                [k * 0.101, 0.44, 0.0, 0.058, 0.066, 2.1],
                [k * 0.103, 0.35, 0.008, 0.0585, 0.067, 2.05],
                [k * 0.104, 0.22, 0.008, 0.048, 0.054, 2.05],
                [k * 0.105, 0.135, 0.008, 0.043, 0.049, 2.05],
                [k * 0.105, 0.125, 0.008, 0.04, 0.046, 2.05],
            ],
            54,
            30,
            ax,
            0,
            open,
            &|p, _| {
                if p.y > 0.8 {
                    let t = smooth(0.96, 0.85, p.y);
                    return mix2(Hips, th, 0.25 + 0.75 * t);
                }
                if p.y > 0.3 {
                    return mix2(th, sh, smooth(0.565, 0.455, p.y));
                }
                mix2(sh, ft, smooth(0.13, 0.08, p.y) * 0.5)
            },
        ));
        g.push(tube(
            &[
                [k * 0.105, 0.175, 0.008, 0.0435, 0.05, 2.1],
                [k * 0.105, 0.12, 0.008, 0.0415, 0.049, 2.1],
                [k * 0.105, 0.085, 0.004, 0.041, 0.054, 2.2],
            ],
            8,
            24,
            ax,
            5,
            open,
            &|p, _| mix2(sh, ft, smooth(0.14, 0.08, p.y)),
        ));
        let boot = [
            [k * 0.105, 0.052, 0.068, 0.02, 0.02, 2.2],
            [k * 0.105, 0.055, 0.058, 0.036, 0.042, 2.5],
            [k * 0.105, 0.056, 0.02, 0.0415, 0.05, 2.6],
            [k * 0.106, 0.05, -0.04, 0.0425, 0.043, 2.8],
            [k * 0.108, 0.04, -0.1, 0.0465, 0.033, 3.0],
            [k * 0.108, 0.034, -0.15, 0.0435, 0.027, 3.0],
            [k * 0.106, 0.03, -0.186, 0.028, 0.02, 2.6],
            [k * 0.105, 0.03, -0.196, 0.012, 0.012, 2.4],
        ];
        let foot = move |_: DVec3, _: f64| vec![(ft, 1.0)];
        let sole_axes = [DVec3::X, DVec3::Y];
        g.push(tube(&boot, 30, 24, sole_axes, 5, [true, true], &foot));
        let sole = boot.map(|b| [b[0], 0.0085, b[2], b[3] * 1.05, 0.0085, 5.0]);
        g.push(tube(&sole, 24, 20, sole_axes, 6, [true, true], &foot));
    }
    merge(g)
}

/// The 1024x1024 sheet of patches, name and number (left half front, right
/// half back).
pub fn suit_texture(name: &str, no: u32, team: &str, colors: [&str; 3], cheat: bool) -> Image {
    let mut g = Canvas::new(1024, 1024);
    g.text_align(TextAlign::Center);
    g.text_baseline(TextBaseline::Middle);
    let [r, gr, b] = Color::hex(colors[0]).linear();
    let lum = f64::from(r) * 0.3 + f64::from(gr) * 0.59 + f64::from(b) * 0.11;
    let ink = if lum > 0.22 { "#15171a" } else { "#ffffff" };
    let t = |g: &mut Canvas, s: &str, x: f64, y: f64, w: f64, px: f64, col: &str, wt: u16| {
        g.fill_style(col);
        g.font(wt, px, false);
        g.fill_text(s, x, y, Some(w));
    };
    #[rustfmt::skip]
    let patches = [
        (150.0, 330.0, 170.0, 74.0, "#1b4fd0", "미리내", "#fff", 46.0),
        (372.0, 330.0, 150.0, 74.0, "#15171a", "번개", "#f6e24a", 46.0),
    ];
    let patch = |g: &mut Canvas, p: (f64, f64, f64, f64, &str, &str, &str, f64)| {
        let (x, y, w, h, bg, s, fg, px) = p;
        g.fill_style(bg);
        g.begin_path();
        g.round_rect(x - w / 2.0, y - h / 2.0, w, h, 10.0);
        g.fill();
        t(g, s, x, y + 2.0, w * 0.9, px, fg, 900);
    };
    for p in patches {
        patch(&mut g, p);
    }
    t(&mut g, team, 256.0, 510.0, 380.0, 70.0, ink, 900);
    patch(
        &mut g,
        (
            256.0,
            640.0,
            230.0,
            66.0,
            "#c9281e",
            "별빛타이어",
            "#fff",
            40.0,
        ),
    );
    // number 0: the pit crew, who have none
    let no = if no == 0 {
        String::new()
    } else {
        no.to_string()
    };
    t(&mut g, name, 372.0, 262.0, 160.0, 34.0, ink, 800);
    t(&mut g, name, 768.0, 230.0, 400.0, 84.0, ink, 900);
    t(&mut g, &no, 768.0, 430.0, 420.0, 270.0, ink, 900);
    t(&mut g, team, 768.0, 640.0, 420.0, 68.0, ink, 900);
    if cheat {
        t(&mut g, "ㅇㅇㅇㅇ", 768.0, 760.0, 400.0, 100.0, ink, 900);
    }
    g.into_image()
}

/// The helmet shared by drivers on foot, with `aO` = 1.
pub fn helmet_geo() -> Geo {
    let mut g = helmet(1.0);
    g.fill("aO", 1.0);
    g
}

// ---------------------------------------------------------------- pose

fn l1() -> f64 {
    (JOINTS[ShL as usize][1] - JOINTS[ThL as usize][1]).hypot(0.004)
}

fn l2() -> f64 {
    JOINTS[ShL as usize][1] - JOINTS[FtL as usize][1]
}

/// Rest translation of a joint from its parent.
fn rest_offset(i: usize) -> DVec3 {
    let parent = PARENTS[i].map_or(DVec3::ZERO, |p| DVec3::from_array(JOINTS[p]));
    DVec3::from_array(JOINTS[i]) - parent
}

fn euler(x: f64, y: f64, z: f64) -> DQuat {
    DQuat::from_rotation_x(x) * DQuat::from_rotation_y(y) * DQuat::from_rotation_z(z)
}

/// How [`Rig::seat`] places the body.
#[derive(Clone, Copy, Debug)]
pub struct Seat {
    /// Single-seater posture rather than a road car.
    pub f1: bool,
    /// Hip height.
    pub y: f64,
    /// The caller poses the arms with [`Rig::hand`].
    pub hands: bool,
}

impl Default for Seat {
    fn default() -> Seat {
        Seat {
            f1: true,
            y: 0.2,
            hands: false,
        }
    }
}

/// The animated skeleton of one driver.
#[derive(Clone, Debug)]
pub struct Rig {
    pub rotations: [DQuat; BONES],
    /// Hip joint position; every other joint keeps its rest offset.
    pub hips: DVec3,
    /// Position and yaw of the whole figure.
    pub position: [f64; 3],
    pub yaw: f64,
    /// Upper lid offset `[y, z]` (blinking).
    pub lid: [f64; 2],
    euler: [[f64; 3]; BONES],
    t: f64,
    blink: f64,
    hip_x: f64,
}

impl Rig {
    /// `phase` offsets the idle motion so that figures do not move in step
    /// (the original uses `Math.random() * 10`).
    pub fn new(phase: f64) -> Rig {
        Rig {
            rotations: [DQuat::IDENTITY; BONES],
            hips: DVec3::from_array(JOINTS[0]),
            position: [0.0; 3],
            yaw: 0.0,
            lid: [0.0; 2],
            euler: [[0.0; 3]; BONES],
            t: phase,
            blink: 2.0,
            hip_x: 0.0,
        }
    }

    /// Ease a joint toward XYZ Euler angles by the factor `k`.
    fn rot(&mut self, b: Bone, x: f64, y: f64, z: f64, k: f64) {
        let c = &mut self.euler[b as usize];
        for (c, v) in c.iter_mut().zip([x, y, z]) {
            *c += (v - *c) * k;
        }
        self.rotations[b as usize] = euler(c[0], c[1], c[2]);
    }

    /// Leg IK: put the ankle `f` ahead of and `d` below the hip.
    fn leg(&mut self, side: &Side, f: f64, d: f64, pitch: f64, k: f64, out: f64) {
        let (l1, l2) = (l1(), l2());
        let dist = (l1 + l2 - 0.004).min(f.hypot(d));
        let a = clamp(
            (l1 * l1 + dist * dist - l2 * l2) / (2.0 * l1 * dist),
            -1.0,
            1.0,
        )
        .acos();
        let knee = PI
            - clamp(
                (l1 * l1 + l2 * l2 - dist * dist) / (2.0 * l1 * l2),
                -1.0,
                1.0,
            )
            .acos();
        let th = f.atan2(d) + a;
        self.rot(side.th, th - self.hip_x, 0.0, out * side.k, k);
        self.rot(side.sh, -knee, 0.0, 0.0, k);
        self.rot(side.ft, knee - th + pitch, 0.0, 0.0, k);
    }

    /// Pose the figure from a pedestrian state. `look` is the head direction
    /// (`lookX`, `lookY`), `random` a uniform 0..1 source for blinking.
    pub fn update(&mut self, ped: &Ped, look: [f64; 2], dt: f64, random: impl FnOnce() -> f64) {
        self.t += dt;
        let t = self.t;
        let s = ped.sp;
        let k = 1.0 - (-dt * 14.0).exp();
        let br = (t * 1.7).sin() * 0.012;
        let st = ped.state;
        self.blink -= dt;
        let bl = if self.blink < 0.0 {
            (clamp(-self.blink / 0.13, 0.0, 1.0) * PI).sin()
        } else {
            0.0
        };
        if self.blink < -0.13 {
            self.blink = 1.5 + random() * 4.0;
        }
        self.lid = [-0.0062 * bl, -0.0012 * bl];
        self.yaw = ped.yaw;
        self.position = ped.p;
        let rest_hip = JOINTS[0][1];
        let mut hip_y = rest_hip;
        self.hip_x = 0.0;
        let leg_h = JOINTS[ThL as usize][1];
        if st == PedState::Tumble || st == PedState::Getup {
            let u = if st == PedState::Getup {
                smooth(0.0, 1.0, ped.t / 1.05)
            } else {
                0.0
            };
            let c = if st == PedState::Tumble { 1.0 } else { 1.0 - u };
            let rx = if st == PedState::Tumble {
                -ped.rx
            } else {
                -1.57 * (1.0 - smooth(0.15, 0.8, ped.t / 1.05))
            };
            self.hips = v3(0.0, 0.12 + (hip_y - 0.12) * u * u, 0.0);
            self.rotations[0] = euler(rx, 0.0, 0.0);
            self.euler[0] = [rx, 0.0, 0.0];
            let f = (t * 11.0).sin();
            let g = (t * 9.0).cos();
            let up = (u * 3.1).sin();
            self.rot(Spine, 0.35 * c, 0.0, 0.0, k);
            self.rot(Chest, 0.3 * c, f * 0.15 * c, 0.0, k);
            self.rot(Head, 0.3 * c, 0.0, 0.0, k);
            self.rot(UaL, 0.9 * c + f * 0.5 * c, 0.0, -0.5 * c, k);
            self.rot(UaR, 1.1 * c - g * 0.5 * c, 0.0, 0.5 * c, k);
            self.rot(FaL, 1.3 * c, 0.0, 0.0, k);
            self.rot(FaR, 1.2 * c, 0.0, 0.0, k);
            self.rot(ThL, 1.0 * c + f * 0.3 * c + 0.9 * up, 0.0, 0.0, k);
            self.rot(ThR, 0.6 * c - g * 0.4 * c, 0.0, 0.0, k);
            self.rot(ShL, -1.4 * c - 1.2 * up, 0.0, 0.0, k);
            self.rot(ShR, -c, 0.0, 0.0, k);
            return;
        }
        if ped.sit {
            self.seat(1.0, k, Seat::default());
            return;
        }
        if st == PedState::Climb {
            let u = clamp(ped.ledge.map_or(0.0, |l| l.t), 0.0, 1.0);
            let c = (u * PI).sin();
            self.hips.y = hip_y;
            self.rot(Hips, -0.5 * c, 0.0, 0.0, k);
            self.rot(Spine, -0.2 * c, 0.0, 0.0, k);
            self.rot(Chest, -0.2 * c, 0.0, 0.0, k);
            self.rot(UaL, 1.9 * (1.0 - u) - 0.5 * u, 0.0, -0.25, k);
            self.rot(UaR, 1.9 * (1.0 - u) - 0.5 * u, 0.0, 0.25, k);
            self.rot(FaL, 0.5 * c, 0.0, 0.0, k);
            self.rot(FaR, 0.5 * c, 0.0, 0.0, k);
            self.rot(ThL, 1.9 * c, 0.0, 0.0, k);
            let swing = (clamp(u * 1.3 - 0.3, 0.0, 1.0) * 3.14).sin();
            self.rot(ThR, 1.2 * swing, 0.0, 0.0, k);
            self.rot(ShL, -1.7 * c, 0.0, 0.0, k);
            self.rot(ShR, -1.3 * c, 0.0, 0.0, k);
            self.rot(Head, 0.2, 0.0, 0.0, k);
            return;
        }
        let air = st == PedState::Air && ped.air > 0.06;
        let run = smooth(2.4, 5.2, s);
        let mv = smooth(0.12, 0.9, s);
        let (cr, land) = (ped.crouch, ped.land);
        if air {
            let up = ped.v[1] > 0.0;
            let u = clamp(ped.v[1] / 4.7, -1.3, 1.0);
            self.hips.y += (hip_y - self.hips.y) * k;
            self.rot(Hips, -0.12 - 0.1 * run, 0.0, 0.0, k);
            self.hip_x = -0.12;
            self.rot(Spine, -0.06, 0.0, 0.0, k);
            self.rot(Chest, -0.05, 0.0, 0.0, k);
            self.rot(ThL, 0.75 + 0.25 * u, 0.0, -0.05, k);
            self.rot(ShL, -1.15 - 0.2 * u, 0.0, 0.0, k);
            self.rot(ThR, 0.1 - 0.35 * u + 0.3 * run, 0.0, 0.05, k);
            self.rot(ShR, -0.65 + 0.2 * u, 0.0, 0.0, k);
            self.rot(FtL, -0.35, 0.0, 0.0, k);
            self.rot(FtR, -0.5, 0.0, 0.0, k);
            let wv = (t * 9.0).sin() * 0.12 * if up { 0.0 } else { 1.0 };
            self.rot(UaL, 0.55 + 0.5 * u, 0.0, -0.42 - wv, k);
            self.rot(UaR, 0.1 + 0.5 * u, 0.0, 0.42 + wv, k);
            self.rot(FaL, 0.7, 0.0, 0.0, k);
            self.rot(FaR, 0.7, 0.0, 0.0, k);
            self.rot(Head, 0.06, 0.0, 0.0, k);
            return;
        }
        let stride = stride_len(s);
        let stance = 0.63 - 0.27 * run;
        let ls = stride * stance;
        let bob = mv
            * (0.018 * (1.0 - run) * (ped.phase * 12.566).cos()
                + 0.042 * run * -(ped.phase * 12.566 - 1.3).cos());
        let lean = -(0.03 * mv + 0.17 * run) - cr * 0.55 - land * 0.4;
        hip_y = rest_hip - 0.012 - 0.022 * mv - 0.035 * run - cr * 0.3 - land * 0.26 + bob;
        self.hips = v3(0.0, hip_y, 0.0);
        self.hip_x = lean * 0.5;
        let tw = (ped.phase * 6.283).sin() * (0.09 + 0.07 * run) * mv;
        self.rot(Hips, lean * 0.5, -tw, ped.lean * 0.6, (k * 2.0).min(1.0));
        self.rot(Spine, lean * 0.35 + br * 0.4, tw * 0.9, 0.0, k);
        self.rot(Chest, lean * 0.3 + br, tw * 1.2, 0.0, k);
        self.rot(Neck, -lean * 0.35, 0.0, 0.0, k);
        self.rot(
            Head,
            -lean * 0.35 + look[1] * 0.5 + (t * 0.5).sin() * 0.03 * (1.0 - mv),
            look[0] * 0.6 + (t * 0.37).sin() * 0.12 * (1.0 - mv),
            0.0,
            k,
        );
        for (side, offset) in SIDES.iter().zip([0.0, 0.5]) {
            let p = (ped.phase + offset) % 1.0;
            let (mut f, mut lift, mut pt);
            if p < stance {
                let u = p / stance;
                f = ls * (0.5 - u) + 0.03 * run;
                pt = 0.32 * (1.0 - run * 0.6) * smooth(0.18, 0.0, u) - 0.62 * smooth(0.62, 1.0, u);
                lift = 0.075 * smooth(0.62, 1.0, u);
            } else {
                let u = (p - stance) / (1.0 - stance);
                let e = u * u * (3.0 - 2.0 * u);
                f = ls * (-0.5 + e) + 0.03 * run + 0.1 * run * (u * 3.14).sin();
                lift = (0.085 + 0.3 * run) * (u.powf(0.8) * 3.14).sin()
                    + 0.075 * (1.0 - u) * (1.0 - u);
                pt = -0.62 * (1.0 - smooth(0.0, 0.45, u))
                    + 0.32 * (1.0 - run * 0.6) * smooth(0.6, 1.0, u);
            }
            f *= mv;
            lift *= mv;
            pt *= mv;
            let down = hip_y - (rest_hip - leg_h) - JOINTS[FtL as usize][1] - lift;
            let ahead = f + (1.0 - mv) * if side.k < 0.0 { 0.02 } else { -0.02 };
            self.leg(side, ahead, down, pt, (k * 2.6).min(1.0), 0.02 + cr * 0.12);
        }
        let sw = (ped.phase * 6.283).sin() * mv;
        let aw = 0.42 + 0.36 * run;
        let el = 0.22 + 1.12 * run + 0.1 * mv;
        match ped.emote.as_str() {
            "angry" => {
                let q = (t * 10.0).sin();
                self.rot(UaR, 2.35 + q * 0.28, 0.0, 0.25, k);
                self.rot(FaR, 0.9 + q * 0.3, 0.0, 0.0, k);
                self.rot(UaL, 0.25, 0.0, -0.65, k);
                self.rot(FaL, 1.7, 0.0, 0.5, k);
            }
            "stop" => {
                let q = (t * 5.0).sin() * 0.1;
                self.rot(UaR, 2.5 + q, 0.0, 0.12, k);
                self.rot(FaR, 0.16 + q, 0.0, 0.0, k);
                self.rot(UaL, -0.05, 0.0, -0.1, k);
                self.rot(FaL, 0.3, 0.0, 0.0, k);
            }
            "cross" => {
                self.rot(UaL, 0.75, 0.0, 0.42, k);
                self.rot(FaL, 1.65, 0.9, 0.35, k);
                self.rot(UaR, 0.7, 0.0, -0.42, k);
                self.rot(FaR, 1.6, -0.9, -0.35, k);
            }
            _ => {
                let k = k * 1.5;
                let base = -lean * 0.4 + 0.1 * run;
                let spread = 0.05 + 0.1 * run + cr * 0.1;
                self.rot(UaL, -sw * aw + base, 0.0, -spread, k);
                self.rot(UaR, sw * aw + base, 0.0, spread, k);
                self.rot(FaL, el + (-sw).max(0.0) * 0.35, 0.0, 0.12 * run, k);
                self.rot(FaR, el + sw.max(0.0) * 0.35, 0.0, -0.12 * run, k);
            }
        }
    }

    /// The seated posture, blended by `a` in 0..=1.
    pub fn seat(&mut self, a: f64, k: f64, o: Seat) {
        self.hips = v3(0.0, JOINTS[0][1] * (1.0 - a) + o.y * a, 0.0);
        let l = if o.f1 { 0.62 } else { 0.32 } * a;
        self.hip_x = l;
        self.rot(Hips, l, 0.0, 0.0, k);
        self.rot(Spine, -0.12 * a, 0.0, 0.0, k);
        self.rot(Chest, -0.16 * a, 0.0, 0.0, k);
        self.rot(Neck, -0.12 * a, 0.0, 0.0, k);
        self.rot(Head, -0.2 * a, 0.0, 0.0, k);
        for side in &SIDES {
            let thigh = if o.f1 { 1.02 } else { 1.15 };
            let shin = if o.f1 { 0.55 } else { 0.95 };
            self.rot(side.th, thigh * a, 0.0, 0.06 * side.k, k);
            self.rot(side.sh, -shin * a, 0.0, 0.0, k);
            self.rot(side.ft, 0.15 * a, 0.0, 0.0, k);
        }
        if !o.hands {
            self.rot(UaL, 0.75 * a, 0.0, -0.12, k);
            self.rot(UaR, 0.75 * a, 0.0, 0.12, k);
            self.rot(FaL, 1.05 * a, 0.0, 0.18, k);
            self.rot(FaR, 1.05 * a, 0.0, -0.18, k);
        }
    }

    /// Joint transforms relative to the figure's origin.
    pub fn world(&self) -> [DMat4; BONES] {
        let mut out = [DMat4::IDENTITY; BONES];
        for i in 0..BONES {
            let at = if i == 0 { self.hips } else { rest_offset(i) };
            let local = DMat4::from_rotation_translation(self.rotations[i], at);
            out[i] = PARENTS[i].map_or(local, |p| out[p] * local);
        }
        out
    }

    /// Skinning matrices for [`body_geo`], relative to the figure's origin.
    pub fn skin_matrices(&self) -> [DMat4; BONES] {
        let mut m = self.world();
        for (m, j) in m.iter_mut().zip(JOINTS) {
            *m *= DMat4::from_translation(-DVec3::from_array(j));
        }
        m
    }

    fn world_rotation(&self, mut i: usize) -> DQuat {
        let mut q = DQuat::IDENTITY;
        loop {
            q = self.rotations[i] * q;
            match PARENTS[i] {
                Some(p) => i = p,
                None => return q,
            }
        }
    }

    /// Arm IK: reach for `target`, bending the elbow toward `pole` (both in
    /// the figure's own frame). `left` picks the arm.
    pub fn hand(&mut self, left: bool, target: DVec3, pole: DVec3) {
        let side = &SIDES[usize::from(!left)];
        let (ua, fa, ha) = (side.ua as usize, side.fa as usize, side.ha as usize);
        let shoulder = self.world()[ua].w_axis.truncate();
        let l1 = rest_offset(fa).length();
        let l2 = rest_offset(ha).length() + 0.07;
        let d = target - shoulder;
        let dist = d.length().min(l1 + l2 - 0.002);
        let d = d.normalize();
        let pv = pole - shoulder;
        let n = (pv - d * pv.dot(d)).normalize();
        let ca = clamp(
            (l1 * l1 + dist * dist - l2 * l2) / (2.0 * l1 * dist),
            -1.0,
            1.0,
        );
        let sa = (1.0 - ca * ca).sqrt();
        let elbow = shoulder + d * (l1 * ca) + n * (l1 * sa);
        self.aim(ua, fa, shoulder, elbow);
        let from = self.world()[fa].w_axis.truncate();
        self.aim(fa, ha, from, shoulder + d * dist);
    }

    fn aim(&mut self, bone: usize, child: usize, from: DVec3, to: DVec3) {
        let parent = PARENTS[bone].map_or(DQuat::IDENTITY, |p| self.world_rotation(p));
        let v = parent.inverse() * (to - from).normalize();
        self.rotations[bone] = DQuat::from_rotation_arc(rest_offset(child).normalize(), v);
    }
}
