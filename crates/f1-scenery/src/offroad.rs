//! `offscene.js`: rock walls, log fences, the tent paddock, canyon mesas and
//! arches, forest cabins, and scattered rocks and cacti.

use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

use f1_core::circuits::{Mark, Wall};
use f1_core::jsmath::{self, hypot, pow, smooth};
use f1_core::people::TEAMS;
use f1_core::terrain::{fbm, noise};
use f1_core::track::{hash, surf};
use f1_gen::geom::{self, merge, v3, DVec3, Geo};
use glam::DMat4;

use crate::builder::*;
use crate::canvas;
use crate::prims::{self, apply, bx, cylinder_ex, moved, painted};
use crate::strip::Sweep;
use crate::types::*;

const STRATA: [&str; 7] = [
    "#b0664a", "#bd7a57", "#a05a41", "#c9936c", "#b06c4c", "#d2a680", "#a5604a",
];

/// Layered sandstone color at a point.
fn strata(y: f64, x: f64, z: f64, k: f64) -> [f64; 3] {
    let t = y * 0.42 * k + noise(x * 0.05, z * 0.05) * 2.2 + 40.0;
    let i = t.floor();
    let f = smooth(0.72, 1.0, t - i);
    let color = |i: f64| hex(STRATA[(i as i64).rem_euclid(7) as usize]).map(f64::from);
    let (a, b) = (color(i), color(i + 1.0));
    let shade = 0.52 + 0.34 * noise(x * 0.7 + 3.0, z * 0.7 + y);
    [0, 1, 2].map(|c| (a[c] + (b[c] - a[c]) * f) * shade)
}

/// Smooth-shaded vertex-colored rock.
#[derive(Default)]
struct Rock {
    pos: Vec<f32>,
    col: Vec<f32>,
    index: Vec<u32>,
}

impl Rock {
    fn push(&mut self, p: DVec3, c: [f64; 3]) {
        prims::push3(&mut self.pos, p);
        self.col.extend(f3(c));
    }

    fn add(self, b: &mut Builder, label: &'static str, material: MaterialId) {
        let mut g = prims::build(self.pos, vec![], vec![], Some(self.index));
        g.set("color", 3, self.col);
        g.compute_vertex_normals();
        b.add(label, &g, material, BOTH);
    }
}

fn rock_material(b: &mut Builder) -> MaterialId {
    let noise = b.tex_id("noise");
    let gravel = b.tex_id("gravel");
    b.mat(Material {
        shader: Shader::Rock,
        roughness: 0.95,
        double_sided: true,
        textures: [Some(noise), None, Some(gravel), None],
        ..Default::default()
    })
}

fn tinted(b: &mut Builder, color: &str, roughness: f64, double_sided: bool) -> MaterialId {
    let c = hex(color);
    b.mat(Material {
        color: v4(c, 1.0),
        roughness: roughness as f32,
        double_sided,
        ..Default::default()
    })
}

/// Instances beside the barrier; `yaw` turns them by a hash instead of along
/// the track.
fn line(b: &Builder, list: &[(usize, f64)], off: f64, hashed_yaw: bool) -> Vec<Instance> {
    let t = b.t;
    list.iter()
        .enumerate()
        .map(|(k, &(i, sg))| {
            let edge = f64::from(if sg > 0.0 { t.bl[i] } else { t.br[i] });
            let d = sg * (edge + off);
            let hb = t.at(i as f64, sg * edge).y;
            let (px, pz) = (f64::from(t.px[i]), f64::from(t.pz[i]));
            let (tx, tz) = (f64::from(t.tx[i]), f64::from(t.tz[i]));
            let yaw = if hashed_yaw {
                hash(k as f64) * 6.0
            } else {
                jsmath::atan2(tx, tz)
            };
            let p = v3(px + tz * d, hb, pz - tx * d);
            Instance::new(prims::trs(p, prims::yaw(yaw), DVec3::ONE))
        })
        .collect()
}

fn tyre_ring(r: f64, tube: f64, tubular: usize) -> Geo {
    let mut g = geom::torus(r, tube, 7, tubular, TAU);
    g.rotate_x(PI / 2.0);
    g
}

pub fn walls(b: &mut Builder) {
    let t = b.t;
    let g = b.g;
    let n = t.n;
    let kind = t.meta.wall;
    let rock = rock_material(b);
    let logs = b.tex(canvas::logs());
    let log_c = hex("#a59f96");
    let log_m = b.mat(Material {
        color: v4(log_c, 1.0),
        textures: [Some(logs), None, None, None],
        roughness: 0.97,
        double_sided: true,
        ..Default::default()
    });
    let tape_t = b.tex(canvas::tape());
    let tape = b.mapped(tape_t, 0.7, true);
    let (mut posts, mut stakes, mut tyres) = (Vec::new(), Vec::new(), Vec::new());
    const CH: usize = 60;
    for sg in [1.0, -1.0] {
        for a in (0..n).step_by(CH) {
            let m = CH.min(n - a);
            let i = (a + (m >> 1)) % n;
            let s = t.s_signed(i);
            if sg == t.pit.side && s > t.pit.a - 30.0 && s < t.pit.b + 30.0 {
                stakes.extend((0..m).step_by(6).map(|q| ((a + q) % n, sg)));
                let o = Sweep {
                    us: 0.5,
                    step: 2,
                    ..Sweep::default()
                };
                b.strip(
                    "tape",
                    (a, m, sg),
                    &[[0.0, 0.82], [0.0, 0.96]],
                    tape,
                    false,
                    o,
                );
                continue;
            }
            if kind == Some(Wall::Log) {
                #[rustfmt::skip]
                let prof = [
                    [0.05, -0.1], [-0.09, 0.06], [-0.13, 0.19], [-0.09, 0.32], [0.02, 0.36],
                    [-0.09, 0.42], [-0.13, 0.55], [-0.09, 0.67], [0.02, 0.71], [-0.08, 0.78],
                    [-0.11, 0.88], [-0.04, 0.99], [0.12, 1.02],
                ];
                let o = Sweep {
                    us: 0.24,
                    step: 2,
                    ..Sweep::default()
                };
                b.strip("logfence", (a, m, sg), &prof, log_m, true, o);
                posts.extend((0..m).step_by(2).map(|q| ((a + q) % n, sg)));
                continue;
            }
            // The wall runs from a 0.9 m bank up to a 9 m cliff.
            #[rustfmt::skip]
            const PR: [[f64; 2]; 8] = [
                [-0.05, -0.4], [0.0, 0.42], [0.35, 0.75], [1.0, 0.9],
                [2.6, 1.0], [5.0, 0.82], [8.5, 0.2], [11.0, -0.6],
            ];
            let pn = PR.len();
            let mut w = Rock::default();
            let (mut q, mut r) = (0usize, 0usize);
            loop {
                let j = (a + q) % n;
                let edge = f64::from(if sg > 0.0 { t.bl[j] } else { t.br[j] });
                let ap = f64::from(g.ap[usize::from(sg <= 0.0)][j]);
                let hb = t.at(j as f64, sg * edge).y;
                let low = smooth(330.0, 430.0, t.s_signed(j).abs());
                let (px, pz) = (f64::from(t.px[j]), f64::from(t.pz[j]));
                let (tx, tz) = (f64::from(t.tx[j]), f64::from(t.tz[j]));
                let nz = fbm(px / 46.0 + sg * 7.0, pz / 46.0 + 5.0);
                let height = 0.85
                    + low
                        * (smooth(0.40, 0.66, nz) * 8.2 + smooth(0.3, 0.5, nz) * 1.0)
                        * smooth(0.6, 5.0, ap);
                let wd = 0.45 + 0.55 * smooth(1.0, 6.0, ap);
                for (k, [o, y]) in PR.into_iter().enumerate() {
                    let jt = if k > 1 && k < pn - 1 { 1.0 } else { 0.0 };
                    let (jf, kf) = (j as f64, k as f64);
                    let d = sg
                        * (edge
                            + o * wd * if height > 3.0 { 1.0 } else { 0.55 }
                            + jt * (hash(jf * 3.3 + kf * 17.0 + sg) - 0.3)
                                * 0.55
                                * jsmath::min(1.0, height / 3.0));
                    let (x, z) = (px + tz * d, pz - tx * d);
                    let lift = if k == 0 {
                        -0.4
                    } else {
                        y * height * (1.0 + jt * (hash(jf * 5.1 + kf * 9.0) - 0.5) * 0.26)
                    };
                    let h = hb + lift - if k > 5 { 0.5 } else { 0.0 };
                    w.push(v3(x, h, z), strata(h, x, z, 0.8));
                    if r > 0 && k > 0 {
                        let p = ((r - 1) * pn + k - 1) as u32;
                        let c = (r * pn + k - 1) as u32;
                        if sg > 0.0 {
                            w.index.extend([p, p + 1, c, p + 1, c + 1, c]);
                        } else {
                            w.index.extend([p, c, p + 1, p + 1, c, c + 1]);
                        }
                    }
                }
                r += 1;
                if q >= m {
                    break;
                }
                q = m.min(q + 2);
            }
            w.add(b, "rockwall", rock);
            let side = if sg > 0.0 { &t.tl } else { &t.tr };
            let k = f64::from(t.k[i]);
            if side[i] == surf::SAND && k.abs() > 0.008 && k * sg < 0.0 {
                tyres.extend((0..m).map(|q| ((a + q) % n, sg)));
            }
        }
    }
    let wood = tinted(b, "#5a3f27", 0.95, false);
    let post = moved(geom::cylinder(0.075, 0.09, 1.5, 7), 0.0, 0.5, 0.0);
    let list = line(b, &posts, 0.14, false);
    b.instanced("posts", &post, wood, list, BOTH);
    if !stakes.is_empty() {
        let white = tinted(b, "#d8d8d2", 0.6, false);
        let stake = moved(geom::cylinder(0.03, 0.035, 1.1, 6), 0.0, 0.5, 0.0);
        let list = line(b, &stakes, 0.03, false);
        b.instanced("stakes", &stake, white, list, BOTH);
    }
    let stack = merge((0..4).map(|k| {
        let ring = moved(
            tyre_ring(0.24, 0.115, 16),
            0.0,
            0.12 + f64::from(k) * 0.225,
            0.0,
        );
        let c = match k {
            3 => "#d8d8d2",
            2 => "#b3261d",
            _ => "#151517",
        };
        painted(ring.to_non_indexed(), hex(c))
    }));
    let vc = b.shared.vc;
    let list = line(b, &tyres, -0.42, true);
    b.instanced("tyrestacks", &stack, vc, list, BOTH);
}

/// The paddock: a tent or truck per team, and hay bales along the pit wall.
pub fn pit(b: &mut Builder) {
    let t = b.t;
    let pb = &b.g.pit_b;
    let sg = pb.side;
    let edge = if sg > 0.0 { &t.bl } else { &t.br };
    const BAY: f64 = 12.0;
    let cnt = ((pb.s1 - pb.s0) / BAY).floor() as usize;
    let x = |v: f64| -sg * v;
    let cloth = b.mat(Material {
        roughness: 0.8,
        double_sided: true,
        ..Default::default()
    });
    let vc = b.shared.vc;
    for k in 0..cnt {
        let i = b.at_s(pb.s0 + (k as f64 + 0.5) * BAY);
        let team = &TEAMS[k % TEAMS.len()];
        let m = b.frame(i, sg, f64::from(edge[i]) + 5.2, 0.0).matrix();
        let (mut solid, mut fabric) = (Vec::new(), Vec::new());
        let ad = |list: &mut Vec<Geo>, g: Geo, c: &str| {
            list.push(apply(painted(g.to_non_indexed(), hex(c)), &m));
        };
        for px in [-3.8, 3.8] {
            for pz in [-4.6, 4.6] {
                let pole = moved(geom::cylinder(0.05, 0.05, 3.0, 8), px, 1.5, pz);
                ad(&mut solid, pole, "#d6d9da");
            }
        }
        let mut roof = cylinder_ex(0.0, 6.6, 1.9, 4, 1, true);
        roof.rotate_y(PI / 4.0);
        roof.scale(0.86, 1.0, 1.05);
        roof.translate(0.0, 3.85, 0.0);
        let odd = k % 2 == 1;
        ad(&mut fabric, roof, if odd { team.c[0] } else { "#ecebe6" });
        #[rustfmt::skip]
        let skirts = [[7.9, 0.03, 0.0, -4.7], [7.9, 0.03, 0.0, 4.7], [0.03, 9.4, -3.95, 0.0], [0.03, 9.4, 3.95, 0.0]];
        for [w, d, px, pz] in skirts {
            let c = if odd { "#ecebe6" } else { team.c[0] };
            ad(&mut fabric, bx(w, 0.5, d, px, 2.72, pz), c);
        }
        ad(
            &mut fabric,
            bx(0.04, 2.4, 8.8, x(3.9), 1.25, 0.0),
            team.c[1],
        );
        ad(&mut solid, bx(1.1, 0.9, 2.2, x(2.7), 0.45, 2.6), "#b3261d");
        ad(
            &mut solid,
            bx(1.12, 0.08, 2.24, x(2.7), 0.93, 2.6),
            "#2a2d30",
        );
        ad(
            &mut solid,
            bx(1.0, 0.75, 1.6, x(2.8), 0.38, -0.6),
            "#2f343a",
        );
        for q in 0..5 {
            let y = 0.13 + f64::from(q) * 0.24;
            let ring = moved(tyre_ring(0.25, 0.12, 14), x(2.6), y, -3.4);
            ad(&mut solid, ring, "#17181a");
        }
        for q in 0..3 {
            let px = x(1.6 + f64::from(q) * 0.66);
            let drum = moved(geom::cylinder(0.29, 0.29, 0.88, 12), px, 0.44, 4.0);
            ad(
                &mut solid,
                drum,
                if q % 2 == 1 { "#c9452b" } else { "#2f5d8c" },
            );
        }
        if k % 3 == 1 {
            let tx = x(8.5);
            ad(&mut solid, bx(2.5, 2.7, 7.6, tx, 2.15, 0.6), team.c[0]);
            ad(&mut solid, bx(2.52, 0.5, 7.62, tx, 1.3, 0.6), team.c[1]);
            ad(&mut solid, bx(2.4, 2.1, 2.0, tx, 1.6, -4.3), "#e9eae8");
            ad(&mut solid, bx(2.2, 0.75, 0.06, tx, 2.1, -5.32), "#14181b");
            for pz in [-4.2, 2.2, 3.4] {
                for s in [-1.05, 1.05] {
                    let mut wheel = geom::cylinder(0.5, 0.5, 0.34, 16);
                    wheel.rotate_z(PI / 2.0);
                    wheel.translate(tx + s, 0.5, pz);
                    ad(&mut solid, wheel, "#151517");
                }
            }
        }
        b.add("paddock", &merge(solid), vc, BOTH);
        b.add("tents", &merge(fabric), cloth, BOTH);
    }

    // Pit wall: a banner and two rows of hay bales.
    let p = t.pit;
    let w = if sg > 0.0 { &t.wl } else { &t.wr };
    let a = b.at_s(p.a);
    let m = jsmath::round((p.b - p.a) / t.ds) as usize;
    let at = |i: usize| f64::from(w[i]) + p.off0 - 0.14;
    let banner_t = b.tex(canvas::offroad_banner());
    let banner = b.mapped(banner_t, 0.7, true);
    let inner = |i: usize| at(i) - 0.02;
    let o = Sweep {
        us: if sg < 0.0 { -1.0 } else { 1.0 } / 14.0,
        off: Some(&inner),
        ..Sweep::default()
    };
    b.strip(
        "pitwall",
        (a, m, sg),
        &[[0.0, 0.12], [0.0, 0.98]],
        banner,
        false,
        o,
    );
    let hay = tinted(b, "#b9923f", 1.0, false);
    let mut bales = Vec::new();
    for q in 0..m {
        let i = (a + q) % t.n;
        let f = b.frame(i, sg, at(i) + 0.3, 0.0).matrix();
        let jog = hash(q as f64) * 0.4 - 0.2;
        bales.push(apply(
            bx(0.5, 0.52, 0.96, 0.0, 0.26, (t.ds - 1.92) / 2.0 + 0.48),
            &f,
        ));
        bales.push(apply(bx(0.5, 0.52, 0.96, 0.0, 0.26, -0.5), &f));
        bales.push(apply(bx(0.48, 0.5, 1.0, 0.02, 0.77, jog), &f));
        if bales.len() >= 90 || q + 1 == m {
            b.add_merged("haybales", std::mem::take(&mut bales), hay, BOTH);
        }
    }
}

/// A lumpy surface of revolution; `shape` is the radius profile.
fn blob(
    r: f64,
    h: f64,
    seed: f64,
    seg: usize,
    ring: usize,
    shape: impl Fn(f64) -> f64,
) -> (Vec<DVec3>, Vec<u32>) {
    let (mut pos, mut index) = (Vec::new(), Vec::new());
    for a in 0..=ring {
        for b in 0..=seg {
            let u = a as f64 / ring as f64;
            let t = b as f64 / seg as f64 * 6.28318;
            let (s, c) = (jsmath::sin(t), jsmath::cos(t));
            let lump = fbm(c * 1.6 + seed, s * 1.6 + u * 1.2 + seed * 3.0);
            let rad = shape(u) * r * (1.0 + (lump - 0.5) * 0.7);
            pos.push(v3(c * rad, u * h, s * rad));
            if a > 0 && b > 0 {
                let v = (a * (seg + 1) + b) as u32;
                let back = seg as u32 + 1;
                index.extend([v, v - 1, v - back - 1, v, v - back - 1, v - back]);
            }
        }
    }
    (pos, index)
}

/// Canyon: table mountains far off and rock arches over the road.
fn mesas(b: &mut Builder, rock: MaterialId) {
    let t = b.t;
    let g = b.g;
    let n = t.n;
    let (cx, cz) = ((g.x0 + g.x1) / 2.0, (g.z0 + g.z1) / 2.0);
    let r0 = jsmath::min(g.x1 - g.x0, g.z1 - g.z0) / 2.0;
    let foot = hex("#a8663c").map(f64::from);
    for k in 0..26 {
        let k = f64::from(k);
        let an = k / 26.0 * 6.283 + hash(k) * 0.2;
        let d = r0 * (0.98 + hash(k * 3.0) * 1.6);
        let x = cx + jsmath::cos(an) * d * 1.15;
        let z = cz + jsmath::sin(an) * d;
        let r = 40.0 + hash(k * 7.0) * 95.0;
        let h = 42.0 + hash(k * 11.0) * 105.0;
        let near = t.nearest_index(x, z);
        if hypot(f64::from(t.px[near]) - x, f64::from(t.pz[near]) - z) < r * 1.7 + 50.0 {
            continue;
        }
        let inside = x > g.x0 && x < g.x1 && z > g.z0 && z < g.z1;
        let y = if inside {
            g.h(x, z)
        } else {
            f64::from(t.py[0])
        } - 9.0;
        let (pos, index) = blob(r, h, k * 2.7, 44, 15, |u| {
            if u < 0.34 {
                1.65 - u * 1.75
            } else if u > 0.97 {
                0.0
            } else {
                1.03 - (u - 0.34) * 0.14 + ((u * 9.0).floor() % 2.0) * 0.035
            }
        });
        let mut mesa = Rock {
            index,
            ..Rock::default()
        };
        for p in pos {
            let p = p + v3(x, y, z);
            let mut c = strata(p.y, p.x, p.z, 0.16);
            if p.y - y < h * 0.3 {
                c = [0, 1, 2].map(|i| c[i] + (foot[i] - c[i]) * 0.5);
            }
            mesa.push(p, c);
        }
        mesa.add(b, "mesa", rock);
    }
    for f in [0.205, 0.61] {
        let mid = (f * n as f64).floor() as i64;
        let mut i = mid as usize;
        let mut best = 1e9;
        for q in -60..60 {
            let j = t.idx(mid + q);
            let capped = t.vcap.as_ref().is_some_and(|v| v[j] < 900.0);
            let v = f64::from(t.k[j]).abs() * 900.0
                + if capped { 9.0 } else { 0.0 }
                + (f64::from(t.bl[j]) + f64::from(t.br[j]) - 24.0).abs() * 0.1;
            if v < best {
                best = v;
                i = j;
            }
        }
        let (bl, br) = (f64::from(t.bl[i]), f64::from(t.br[i]));
        let width = (bl + br) / 2.0 + 4.5;
        let m = b.frame(i, 1.0, (bl - br) / 2.0, 0.0).matrix();
        const N: usize = 26;
        const M: usize = 11;
        let mut arch = Rock::default();
        for a in 0..=N {
            for c in 0..=M {
                let ang = a as f64 / N as f64 * PI;
                let w = c as f64 / M as f64 * 6.283;
                let thick = 3.1
                    + 2.6 * pow(jsmath::cos(ang).abs(), 3.0)
                    + (fbm(a as f64 * 0.5 + f * 9.0, c as f64 * 0.6) - 0.5) * 1.7;
                let px = -jsmath::cos(ang) * width;
                let py = pow(jsmath::sin(ang), 0.62) * 11.5 - 1.5;
                let (nx, ny) = (-jsmath::cos(ang), jsmath::sin(ang));
                let v = m.transform_point3(v3(
                    px + nx * jsmath::cos(w) * thick,
                    py + ny * jsmath::cos(w) * thick * 0.8 + 0.9,
                    jsmath::sin(w) * thick * 1.25,
                ));
                arch.push(v, strata(v.y, v.x, v.z, 0.7));
                if a > 0 && c > 0 {
                    let q = (a * (M + 1) + c) as u32;
                    let back = M as u32 + 1;
                    arch.index
                        .extend([q, q - back - 1, q - 1, q, q - back, q - back - 1]);
                }
            }
        }
        arch.add(b, "arch", rock);
    }
}

/// Forest: log cabins and wood piles.
fn cabins(b: &mut Builder) {
    let t = b.t;
    let g = b.g;
    let n = t.n;
    let vc = b.shared.vc;
    let mut c = 0;
    for k in 0..90 {
        if c >= 9 {
            break;
        }
        let k = f64::from(k);
        let i = (hash(k * 5.3) * n as f64).floor() as usize;
        let sg = if hash(k) > 0.5 { 1.0 } else { -1.0 };
        let edge = f64::from(if sg > 0.0 { t.bl[i] } else { t.br[i] });
        if g.ap[usize::from(sg <= 0.0)][i] < 5.5 || t.s_signed(i).abs() < 330.0 {
            continue;
        }
        let d = edge + 12.0 + hash(k * 3.0) * 6.0;
        let (tx, tz) = (f64::from(t.tx[i]), f64::from(t.tz[i]));
        let x = f64::from(t.px[i]) + tz * sg * d;
        let z = f64::from(t.pz[i]) - tx * sg * d;
        if g.near_stand(t, x, z) {
            continue;
        }
        c += 1;
        let yaw = jsmath::atan2(-tx, -tz) + if sg > 0.0 { 0.0 } else { PI };
        let m = DMat4::from_rotation_translation(prims::yaw(yaw), v3(x, g.h(x, z) - 0.25, z));
        let mut parts = Vec::new();
        let mut ad = |g: Geo, q: &str| parts.push(apply(painted(g.to_non_indexed(), hex(q)), &m));
        let log = |r: f64, len: f64, seg: usize, along_x: bool, p: [f64; 3]| {
            let mut g = geom::cylinder(r, r, len, seg);
            if along_x {
                g.rotate_z(PI / 2.0);
            } else {
                g.rotate_x(PI / 2.0);
            }
            g.translate(p[0], p[1], p[2]);
            g
        };
        if c % 3 == 0 {
            for y in 0..5 {
                for q in 0..5 - y {
                    let px = (f64::from(q) - f64::from(4 - y) / 2.0) * 0.55;
                    let p = [px, 0.3 + f64::from(y) * 0.47, 0.0];
                    let color = ["#6b4a2c", "#7a5735", "#5c3f25"][((q + y) % 3) as usize];
                    ad(log(0.27, 6.0, 9, false, p), color);
                }
            }
        } else {
            for y in 0..9 {
                let h = f64::from(y) * 0.3;
                let odd = y % 2 == 1;
                for s in [-1.0, 1.0] {
                    let side = log(0.16, 7.2, 8, false, [s * 2.7, 0.3 + h, 0.0]);
                    ad(side, if odd { "#6b4a2c" } else { "#5e4026" });
                    let end = log(0.16, 6.0, 8, true, [0.0, 0.45 + h, s * 3.2]);
                    ad(end, if odd { "#5e4026" } else { "#74522f" });
                }
            }
            for s in [-1.0, 1.0] {
                let mut roof = bx(3.9, 0.14, 8.2, 0.0, 0.0, 0.0);
                roof.rotate_z(-s * 0.62);
                roof.translate(s * 1.5, 3.9, 0.0);
                ad(roof, "#39423a");
            }
            for s in [-1.0, 1.0] {
                let mut gable = cylinder_ex(0.0, 2.75, 1.95, 3, 1, false);
                gable.scale(1.0, 1.0, 0.12);
                gable.translate(0.0, 3.9, s * 3.2);
                ad(gable, "#5e4026");
            }
            ad(bx(0.08, 2.0, 1.1, 2.88, 1.2, 0.4), "#2f2013");
            for pz in [-1.9, 2.2] {
                ad(bx(0.08, 0.9, 0.9, 2.88, 1.7, pz), "#e8c987");
            }
            ad(bx(0.6, 2.6, 0.6, -1.2, 4.6, 1.6), "#6f6a63");
        }
        b.add("cabin", &merge(parts), vc, BOTH);
    }
}

fn boulder() -> Geo {
    let pos = prims::icosahedron_points(1.0, 1)
        .into_iter()
        .flat_map(|v| {
            let k = 1.0 + (noise(v.x * 1.7 + 5.0, v.y * 1.7 + v.z * 2.3) - 0.5) * 0.7;
            [
                (v.x * k * 1.15) as f32,
                (v.y * k * 0.72) as f32,
                (v.z * k) as f32,
            ]
        })
        .collect();
    let mut g = Geo::from_positions(pos);
    g.compute_vertex_normals();
    g
}

fn cactus() -> Geo {
    let pillar = |r: f64, h: f64, x: f64, y: f64| moved(prims::capsule(r, h, 4, 9), x, y, 0.0);
    let mut parts = vec![pillar(0.3, 3.6, 0.0, 1.9)];
    for (s, y, h) in [(1.0, 1.7, 1.3), (-1.0, 2.3, 1.0)] {
        let mut elbow = prims::capsule(0.19, 0.55, 3, 8);
        elbow.rotate_z(PI / 2.0);
        elbow.translate(s * 0.5, y, 0.0);
        parts.push(elbow);
        parts.push(pillar(0.19, h, s * 0.86, y + h * 0.5 + 0.1));
    }
    merge(parts)
}

/// Rocks and cacti strewn beyond the walls.
fn scatter(b: &mut Builder) {
    let t = b.t;
    let g = b.g;
    let n = t.n;
    let mesa = t.meta.look.mark == Some(Mark::Mesa);
    let colors: [&str; 3] = if mesa {
        ["#9c5230", "#b46a41", "#8a4528"]
    } else {
        ["#6d6b62", "#5b5f52", "#7a776c"]
    };
    const ROCKS: usize = 520;
    const CACTI: usize = 260;
    const CELL: f64 = 250.0;
    let cell = |x: f64, z: f64| ((x / CELL).floor() as i64, (z / CELL).floor() as i64);
    let mut rocks = BTreeMap::<(i64, i64), Vec<Instance>>::new();
    let mut cacti = BTreeMap::<(i64, i64), Vec<Instance>>::new();
    let (mut c, mut kc) = (0, 0);
    let mut i_t = 0u32;
    while i_t < 5200 && (c < ROCKS || kc < CACTI) {
        let step = i_t;
        i_t += 1;
        let tf = f64::from(step);
        let i = (hash(tf * 1.7 + 3.0) * n as f64).floor() as usize;
        let sg = if hash(tf * 2.9) > 0.5 { 1.0 } else { -1.0 };
        let edge = f64::from(if sg > 0.0 { t.bl[i] } else { t.br[i] });
        let d = edge + 13.0 + pow(hash(tf * 4.1), 2.0) * 240.0;
        let x = f64::from(t.px[i]) + f64::from(t.tz[i]) * sg * d;
        let z = f64::from(t.pz[i]) - f64::from(t.tx[i]) * sg * d;
        let u = jsmath::round((x - g.x0) / g.c);
        let v = jsmath::round((z - g.z0) / g.c);
        if u < 1.0
            || v < 1.0
            || u >= (g.w - 1) as f64
            || v >= (g.h - 1) as f64
            || g.e[v as usize * g.w + u as usize] < 13.0
            || g.near_stand(t, x, z)
        {
            continue;
        }
        let y = g.h(x, z);
        if mesa && step % 2 == 1 && kc < CACTI {
            let s = 0.7 + hash(tf) * 0.75;
            let size = v3(s, s * (0.8 + hash(tf * 6.0) * 0.5), s);
            let r = prims::euler(0.0, hash(tf * 8.0) * 6.0, 0.0);
            cacti
                .entry(cell(x, z))
                .or_default()
                .push(Instance::new(prims::trs(v3(x, y - 0.1, z), r, size)));
            kc += 1;
        } else if c < ROCKS {
            let s = 0.3 + pow(hash(tf * 5.7), 3.0) * 3.4;
            let r = prims::euler(hash(tf) * 0.5, hash(tf * 8.0) * 6.0, 0.0);
            let mut rock = Instance::new(prims::trs(v3(x, y + s * 0.15, z), r, DVec3::splat(s)));
            rock.color = v4(hex(colors[step as usize % 3]), 1.0);
            rocks.entry(cell(x, z)).or_default().push(rock);
            c += 1;
        }
    }
    let stone = b.mat(Material {
        roughness: 0.95,
        flat: true,
        ..Default::default()
    });
    let rock = boulder();
    for list in rocks.into_values() {
        b.instanced("rocks", &rock, stone, list, BOTH);
    }
    let green = hex("#4c6b34");
    let skin = b.mat(Material {
        shader: Shader::Cactus,
        color: v4(green, 1.0),
        roughness: 0.9,
        ..Default::default()
    });
    let plant = cactus();
    for list in cacti.into_values() {
        b.instanced("cacti", &plant, skin, list, BOTH);
    }
}

pub fn marks(b: &mut Builder) {
    if b.t.meta.look.mark == Some(Mark::Mesa) {
        let rock = rock_material(b);
        mesas(b, rock);
    } else {
        cabins(b);
    }
    scatter(b);
}
