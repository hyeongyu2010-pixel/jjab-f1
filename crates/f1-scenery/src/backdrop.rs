//! `backdrop` (distant ground, mountains, water) and `landmark`.

use std::collections::BTreeSet;
use std::f64::consts::PI;

use f1_core::circuits::{Mark, Trees};
use f1_core::jsmath::{self, hypot, pow, smooth};
use f1_core::terrain::{fbm, noise};
use f1_core::track::hash;
use f1_gen::geom::{self, merge, v3, DVec3, Geo};
use glam::DMat4;

use crate::builder::*;
use crate::canvas;
use crate::prims::{self, bx, cylinder_ex, moved};
use crate::types::*;

/// Angular pieces the ring around the circuit is cut into for culling.
const SECTORS: usize = 8;

fn water_level(b: &Builder) -> f64 {
    let py = &b.t.py;
    if b.t.meta.look.mark == Some(Mark::Sea) {
        py.iter()
            .copied()
            .map(f64::from)
            .fold(f64::INFINITY, f64::min)
            - 9.0
    } else {
        f64::from(py[0]) - 5.0
    }
}

/// The triangles of `g` with index range `range`, with only their vertices.
fn piece(g: &Geo, range: &[u32]) -> Geo {
    let used: BTreeSet<u32> = range.iter().copied().collect();
    let used: Vec<u32> = used.into_iter().collect();
    let index = range
        .iter()
        .map(|i| used.binary_search(i).expect("used") as u32)
        .collect();
    let mut out = Geo::default();
    for a in &g.attrs {
        let data = used
            .iter()
            .flat_map(|&i| {
                let at = i as usize * a.size;
                a.data[at..at + a.size].iter().copied()
            })
            .collect();
        out.set(a.name, a.size, data);
    }
    out.index = Some(index);
    out
}

pub fn backdrop(b: &mut Builder) {
    let t = b.t;
    let g = b.g;
    let l = &t.meta.look;
    let (cx, cz) = ((g.x0 + g.x1) / 2.0, (g.z0 + g.z1) / 2.0);
    let avg = t.py.iter().copied().map(f64::from).sum::<f64>() / t.n as f64;
    let alps = l.mark == Some(Mark::Alps);
    let spokes: usize = if alps { 560 } else { 220 };
    #[rustfmt::skip]
    let rings: &[f64] = if alps {
        &[0.0, 0.12, 0.28, 0.5, 0.8, 1.2, 1.6, 2.0, 2.35, 2.7, 3.05, 3.4, 3.75, 4.1, 4.5, 4.9,
          5.3, 5.7, 6.1, 6.6, 7.1, 7.7, 8.6]
    } else {
        &[0.0, 0.12, 0.28, 0.5, 0.8, 1.2, 1.8, 2.6, 3.6, 5.0, 7.0, 8.6]
    };
    let (hx, hz) = ((g.x1 - g.x0) / 2.0, (g.z1 - g.z0) / 2.0);
    let water_y = water_level(b);
    let grass = turf(l.grass);
    let (mut pos, mut col, mut index) = (Vec::new(), Vec::new(), Vec::new());
    for (r, &ring) in rings.iter().enumerate() {
        for a in 0..=spokes {
            let an = a as f64 / spokes as f64 * 6.28318;
            let (dx, dz) = (jsmath::cos(an), jsmath::sin(an));
            let k = jsmath::min(
                hx / jsmath::max(1e-4, dx.abs()),
                hz / jsmath::max(1e-4, dz.abs()),
            );
            let d = k - 14.0 + ring * 1000.0;
            let (x, z) = (cx + dx * d, cz + dz * d);
            let h = if r == 0 {
                g.h(x, z) - 1.2
            } else {
                let e = g.h(cx + dx * (k - 16.0), cz + dz * (k - 16.0));
                let s = smooth(0.0, 2.2, ring);
                let peaks = if alps {
                    let ridge = |v: f64| 1.0 - (v * 2.0 - 1.0).abs();
                    (pow(fbm(x / 2100.0 + 1.0, z / 2100.0 + 4.0), 1.6) * 1900.0
                        + pow(ridge(fbm(x / 900.0 + 7.0, z / 900.0 + 2.0)), 3.0) * 820.0
                        + pow(ridge(noise(x / 260.0 + 3.0, z / 260.0)), 2.0) * 170.0
                        + (noise(x / 95.0, z / 95.0 + 8.0) - 0.5) * 70.0)
                        * smooth(1.6, 5.6, ring)
                } else {
                    0.0
                };
                let mut h = (e - 1.2) * (1.0 - s)
                    + (avg - 6.0) * s
                    + (fbm(x / 1300.0 + 5.0, z / 1300.0) - 0.4)
                        * l.hills
                        * (2.2 + ring * 1.6)
                        * smooth(0.05, 1.2, ring)
                    + peaks
                    + (fbm(x / 190.0, z / 190.0) - 0.5) * 14.0 * smooth(0.05, 0.5, ring);
                if l.mark == Some(Mark::Sea) && dx < -0.2 {
                    h = water_y - 12.0;
                }
                if l.mark == Some(Mark::Dome) && ring < 1.5 {
                    h = water_y - 5.0;
                }
                h
            };
            prims::push3(&mut pos, v3(x, h, z));
            let f = fbm(x / 240.0 + 9.0, z / 240.0);
            let wood = smooth(0.42, 0.55, f) * if l.trees == Trees::Conifer { 1.0 } else { 0.8 };
            let shade = 0.75 + 0.5 * noise(x / 90.0, z / 90.0);
            let mut c = grass.map(|v| v * shade);
            let mix = |c: &mut [f64; 3], to: [f64; 3], k: f64| {
                for (c, to) in c.iter_mut().zip(to) {
                    *c += (to - *c) * k;
                }
            };
            mix(&mut c, [0.03, 0.055, 0.022], wood);
            if alps && h > avg + 520.0 {
                let v = h - avg + (noise(x / 120.0, z / 120.0) - 0.5) * 300.0;
                mix(&mut c, [0.2, 0.195, 0.19], smooth(520.0, 820.0, v));
            }
            col.extend(f3(c));
            if r > 0 && a > 0 {
                let v = (r * (spokes + 1) + a) as u32;
                let back = spokes as u32 + 1;
                index.extend([v, v - 1, v - back - 1, v, v - back - 1, v - back]);
            }
        }
    }
    let mut mesh = prims::build(pos, vec![], vec![], Some(index));
    mesh.set("color", 3, col);
    mesh.compute_vertex_normals();
    let up: f64 = mesh
        .attr("normal")
        .expect("normal")
        .data
        .chunks(3)
        .map(|n| f64::from(n[1]))
        .sum();
    if up < 0.0 {
        for tri in mesh.index.as_mut().expect("indexed").chunks_mut(3) {
            tri.swap(0, 1);
        }
        mesh.compute_vertex_normals();
    }
    let noise_tex = b.tex_id("noise");
    let mut user = [[0.0; 4]; 8];
    user[0][0] = if alps { (avg + 900.0) as f32 } else { 1e6 };
    let mat = b.mat(Material {
        shader: Shader::Mountains,
        roughness: 1.0,
        textures: [Some(noise_tex), None, None, None],
        user,
        ..Default::default()
    });
    let index = mesh.index.clone().expect("indexed");
    let per_spoke = 6;
    let row = spokes * per_spoke;
    for s in 0..SECTORS {
        let (from, to) = (s * spokes / SECTORS, (s + 1) * spokes / SECTORS);
        let range: Vec<u32> = index
            .chunks(row)
            .flat_map(|ring| ring[from * per_spoke..to * per_spoke].iter().copied())
            .collect();
        b.add("backdrop", &piece(&mesh, &range), mat, NONE);
    }

    if matches!(l.mark, Some(Mark::Sea | Mark::Dome)) {
        let sea = l.mark == Some(Mark::Sea);
        let c = hex(if sea { "#1d3b44" } else { "#1b3338" });
        let normals = b.tex_id("grass");
        let water = b.mat(Material {
            shader: Shader::Water,
            color: v4(c, 1.0),
            roughness: 0.12,
            metalness: 0.1,
            textures: [None, None, Some(normals), None],
            ..Default::default()
        });
        let mut plane = geom::plane(16000.0, 16000.0);
        plane.rotate_x(-PI / 2.0);
        let x = if sea { cx - hx - 7700.0 } else { cx };
        let at = DMat4::from_translation(v3(x, water_y, cz));
        b.add_at("water", &plane, water, at, NONE);
    }
}

/// `setHSL` in linear working space.
fn hsl(h: f64, s: f64, l: f64) -> [f32; 3] {
    let p = if l <= 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let q = 2.0 * l - p;
    let channel = |t: f64| {
        let t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            q + (p - q) * 6.0 * t
        } else if t < 0.5 {
            p
        } else if t < 2.0 / 3.0 {
            q + (p - q) * 6.0 * (2.0 / 3.0 - t)
        } else {
            q
        };
        v as f32
    };
    [channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0)]
}

/// A spot `d` metres beside sample `i`, on the terrain.
fn beside(b: &Builder, i: usize, sg: f64, d: f64) -> DVec3 {
    let t = b.t;
    let x = f64::from(t.px[i]) + f64::from(t.tz[i]) * sg * d;
    let z = f64::from(t.pz[i]) - f64::from(t.tx[i]) * sg * d;
    v3(x, b.g.h(x, z), z)
}

fn color_mat(b: &mut Builder, color: &str, roughness: f64, metalness: f64) -> MaterialId {
    b.std(hex(color), roughness, metalness)
}

fn wheel(b: &mut Builder) {
    let t = b.t;
    let i = t.idx(jsmath::round(-160.0 / t.ds) as i64);
    let mut p = beside(b, i, -t.pit.side, 105.0);
    p.y -= 1.0;
    let yaw = jsmath::atan2(f64::from(t.tz[0]), -f64::from(t.tx[0])) + 0.5;
    let group = DMat4::from_rotation_translation(prims::yaw(yaw), p);
    const R: f64 = 24.0;
    let white = color_mat(b, "#eceeee", 0.5, 0.3);
    let colors = [
        "#d5362c", "#f1c232", "#2f78c4", "#3a9d5d", "#e8762c", "#7a4aa0",
    ];
    let mut frame: Vec<Geo> = [-1.6, 1.6]
        .map(|s| moved(geom::torus(R, 0.28, 8, 64, PI * 2.0), 0.0, 0.0, s))
        .into();
    let mut cars: Vec<Vec<Geo>> = vec![Vec::new(); colors.len()];
    let car = geom::sphere(1.5, 12, 10);
    for k in 0..24 {
        let a = f64::from(k) / 24.0 * 6.283;
        let mut spoke = bx(0.14, R, 0.14, 0.0, R / 2.0, 0.0);
        spoke.rotate_z(a);
        frame.push(spoke);
        cars[k as usize % colors.len()].push(moved(
            car.clone(),
            jsmath::cos(a) * R,
            jsmath::sin(a) * R,
            0.0,
        ));
    }
    let hub = group * DMat4::from_translation(v3(0.0, R + 4.0, 0.0));
    let first = b.chunks.len();
    b.add_at("wheel", &merge(frame), white, hub, NONE);
    for (c, parts) in colors.iter().zip(cars) {
        let mat = color_mat(b, c, 0.35, 0.0);
        b.add_at("wheel", &merge(parts), mat, hub, CAST);
    }
    for chunk in &mut b.chunks[first..] {
        chunk.anim = Anim::Wheel;
    }
    let mut legs = Vec::new();
    for s in [-1.0, 1.0] {
        for q in [-1.0, 1.0] {
            let mut leg = bx(0.8, R + 7.0, 0.8, 0.0, 0.0, 0.0);
            leg.rotate_z(q * 0.24);
            leg.translate(q * 6.0, (R + 4.0) / 2.0, s * 3.0);
            legs.push(leg);
        }
    }
    b.add_at("wheellegs", &merge(legs), white, group, CAST);
}

fn tower(b: &mut Builder) {
    let t = b.t;
    let i = t.idx(t.corners.get(15).map_or(0, |c| c.i) as i64);
    let p = beside(b, i, 1.0, 78.0);
    let group = DMat4::from_rotation_translation(prims::yaw(1.0), p);
    let red = color_mat(b, "#b5231f", 0.45, 0.0);
    let white = color_mat(b, "#e8e8e4", 0.5, 0.0);
    let tubes = (-4..=4).map(|j| {
        let j = f64::from(j);
        let points = [
            [j * 0.7, 0.0, 12.0 - j.abs() * 0.6],
            [j * 0.75, 22.0, 6.0],
            [j * 0.9, 60.0, 4.5],
            [j * 1.1, 74.0, 1.0],
            [j * 1.2, 77.0, -7.0],
        ];
        prims::tube_geometry(&points, 40, 0.3, 8)
    });
    b.add_at("tower", &merge(tubes), red, group, CAST);
    let drum = |top: f64, bottom: f64, h: f64, seg: usize, y: f64| {
        moved(cylinder_ex(top, bottom, h, seg, 1, false), 0.0, y, 0.0)
    };
    b.add_at("tower", &drum(2.6, 2.6, 68.0, 16, 34.0), white, group, CAST);
    b.add_at("tower", &drum(6.5, 5.4, 3.0, 24, 69.0), white, group, NONE);
    let glass = b.shared.glass;
    b.add_at("tower", &drum(6.6, 6.6, 2.4, 24, 71.5), glass, group, NONE);
}

/// The renderer has no wireframe mode: each edge becomes a thin prism.
fn lattice(radius: f64, detail: usize) -> Geo {
    let points = prims::icosahedron_points(radius, detail);
    let key = |p: DVec3| [p.x, p.y, p.z].map(|v| (v * 1000.0).round() as i64);
    let mut seen = BTreeSet::new();
    let (mut pos, mut index) = (Vec::new(), Vec::new());
    for tri in points.chunks(3) {
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let (a, b) = (tri[a], tri[b]);
            let (ka, kb) = (key(a), key(b));
            if !seen.insert((ka.min(kb), ka.max(kb))) {
                continue;
            }
            let dir = (b - a).normalize();
            let out = (a + b).normalize();
            let side = dir.cross(out).normalize();
            let base = (pos.len() / 3) as u32;
            for end in [a, b] {
                for k in 0..3 {
                    let (s, c) = (f64::from(k) / 3.0 * 2.0 * PI).sin_cos();
                    prims::push3(&mut pos, end + (side * c + out * s) * 0.07);
                }
            }
            for k in 0..3 {
                let n = (k + 1) % 3;
                let (p, q, r, s) = (base + k, base + n, base + 3 + n, base + 3 + k);
                index.extend([p, q, r, p, r, s]);
            }
        }
    }
    let mut g = prims::build(pos, vec![], vec![], Some(index));
    g.compute_vertex_normals();
    g
}

fn dome(b: &mut Builder) {
    let t = b.t;
    let i = t.idx((t.n as f64 * 0.45) as i64);
    let mut p = beside(b, i, 1.0, 66.0);
    p.y += 20.0;
    let mat = b.mat(Material {
        color: v4(hex("#c9d2d6"), 1.0),
        roughness: 0.4,
        metalness: 0.6,
        double_sided: true,
        ..Default::default()
    });
    let at = DMat4::from_translation(p);
    b.add_at("dome", &lattice(31.0, 4), mat, at, NONE);
    b.add_at("dome", &lattice(30.4, 3), mat, at, NONE);
}

/// Distant city blocks.
fn city(b: &mut Builder, count: usize, whole: bool) {
    let t = b.t;
    let g = b.g;
    let (cx, cz) = ((g.x0 + g.x1) / 2.0, (g.z0 + g.z1) / 2.0);
    let r0 = hypot(g.x1 - g.x0, g.z1 - g.z0) / 2.0;
    let tex = b.tex(canvas::windows());
    let mat = b.mapped(tex, 0.7, false);
    let avg = f64::from(t.py[0]);
    let block = bx(1.0, 1.0, 1.0, 0.0, 0.5, 0.0);
    let mut sectors: Vec<Vec<Instance>> = vec![Vec::new(); SECTORS];
    for i in 0..count {
        let k = i as f64;
        let a = if whole {
            hash(k) * 6.283
        } else {
            1.9 + hash(k) * 1.5
        };
        let d = r0 + 120.0 + pow(hash(k * 3.3), 1.4) * 2300.0;
        let h = 14.0 + pow(hash(k * 7.7), 2.4) * if whole { 95.0 } else { 170.0 };
        let w = 13.0 + hash(k * 1.7) * 18.0;
        let p = v3(cx + jsmath::cos(a) * d, avg - 22.0, cz + jsmath::sin(a) * d);
        let size = v3(w, h + 18.0, w * (0.7 + hash(k * 9.0) * 0.5));
        let color = hsl(
            0.08 + hash(k * 11.0) * 0.05,
            0.12,
            0.5 + hash(k * 13.0) * 0.35,
        );
        let sector = (a / (2.0 * PI) * SECTORS as f64) as usize % SECTORS;
        sectors[sector].push(Instance {
            transform: prims::trs(p, prims::yaw(hash(k * 5.0) * 1.5), size),
            color: v4(color, 1.0),
            param: [0.0; 4],
        });
    }
    for list in sectors {
        b.instanced("city", &block, mat, list, NONE);
    }
}

pub fn landmark(b: &mut Builder) {
    match b.t.meta.look.mark {
        Some(Mark::Wheel) => wheel(b),
        Some(Mark::Tower) => tower(b),
        Some(Mark::City) => city(b, 900, true),
        Some(Mark::Dome) => {
            dome(b);
            city(b, 260, false);
        }
        _ => {}
    }
}
