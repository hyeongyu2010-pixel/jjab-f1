//! 바다와 먼 산.

use std::f64::consts::{PI, TAU};

use f1_core::city::plan::{PROMENADE, SHORE};
use f1_core::city::{land, unwarp, warp, SEA};
use f1_core::jsmath::{cos, exp, sin, smooth};
use f1_core::terrain::{fbm, noise};
use f1_gen::geom::{self, v3};
use glam::DMat4;

use super::Site;
use crate::builder::*;
use crate::types::*;

const SECTORS: usize = 12;
const SPOKES: usize = 288;
/// 시가지 서킷의 둘레 산과, 서킷들이 놓인 들판이 넓은 자유 주행의 산.
const NEAR: [f64; 14] = [
    2300.0, 2500.0, 2800.0, 3200.0, 3600.0, 4000.0, 4500.0, 5000.0, 5600.0, 6300.0, 7000.0, 7800.0,
    8600.0, 9400.0,
];
/// 들판이 끝나는 거리.
pub(super) const FIELD: f64 = 6400.0;
const FAR: [f64; 14] = [
    6400.0, 6600.0, 6800.0, 7050.0, 7350.0, 7700.0, 8100.0, 8600.0, 9100.0, 9700.0, 10_400.0,
    11_200.0, 12_100.0, 13_100.0,
];
/// 먼바다의 섬: `[x, z, 높이, 폭]`.
const ISLES: [[f64; 4]; 4] = [
    [-2100.0, 2700.0, 150.0, 330.0],
    [-1500.0, 3300.0, 90.0, 240.0],
    [1900.0, 3900.0, 230.0, 520.0],
    [3600.0, 2500.0, 120.0, 300.0],
];

fn height(x: f64, z: f64, r: f64, wide: bool) -> f64 {
    let [_, v] = unwarp(x, z);
    let base = land(x, z, v)[0];
    let inland = smooth(500.0, -900.0, z);
    let hills = (fbm(x / 1500.0 + 5.0, z / 1500.0 + 2.0) - 0.28).max(0.0) * 900.0
        + (fbm(x / 380.0, z / 380.0) - 0.5) * 70.0;
    let (rise, sunk) = if wide {
        // 들판과 겹치는 곳에서는 살짝 밑에 깔린다
        (smooth(6450.0, 8700.0, r), 1.5 * smooth(7100.0, 6800.0, r))
    } else {
        (smooth(2350.0, 5200.0, r), 0.0)
    };
    base - sunk + hills.max(0.0) * inland * rise
}

pub(super) fn surroundings(b: &mut Builder, site: &Site) {
    let wide = site.race.is_none();
    let rings = if wide { FAR } else { NEAR };
    let noise_tex = b.tex_id("noise");
    let mut user = [[0.0; 4]; 8];
    user[0][0] = 1e6;
    let hills = b.mat(Material {
        shader: Shader::Mountains,
        textures: [Some(noise_tex), None, None, None],
        user,
        ..Default::default()
    });
    let grid = |b: &mut Builder, f: &dyn Fn(usize, usize) -> [f64; 3], w: usize, h: usize| {
        let mut m = Mesh::default();
        for j in 0..=h {
            for i in 0..=w {
                let p = f(i, j);
                let (a, c) = (f((i + 1).min(w), j), f(i.saturating_sub(1), j));
                let (d, e) = (f(i, (j + 1).min(h)), f(i, j.saturating_sub(1)));
                let n = (v3(a[0], a[1], a[2]) - v3(c[0], c[1], c[2]))
                    .cross(v3(d[0], d[1], d[2]) - v3(e[0], e[1], e[2]))
                    .normalize_or(glam::DVec3::Y);
                let n = if n.y < 0.0 { -n } else { n };
                let wood = smooth(0.38, 0.52, fbm(p[0] / 260.0 + 9.0, p[2] / 260.0));
                let shade = 0.75 + 0.5 * noise(p[0] / 90.0, p[2] / 90.0);
                let grass = [0.10, 0.135, 0.055].map(|v| v * shade);
                let col: [f64; 3] =
                    std::array::from_fn(|k| grass[k] + ([0.03, 0.055, 0.022][k] - grass[k]) * wood);
                let v = unwarp(p[0], p[2])[1];
                let sand = smooth(PROMENADE - 8.0, PROMENADE + 14.0, v) * smooth(9.0, 5.0, p[1]);
                let isle = if v > SHORE + 200.0 { 0.0 } else { sand };
                let col: [f64; 3] =
                    std::array::from_fn(|k| col[k] + ([0.5, 0.43, 0.31][k] - col[k]) * isle);
                let c = f3(col);
                m.vertices.push(Vertex {
                    position: f3(p),
                    normal: f3([n.x, n.y, n.z]),
                    uv: [0.0; 2],
                    color: [c[0], c[1], c[2], 1.0],
                });
                if i < w && j < h {
                    let k = (j * (w + 1) + i) as u32;
                    let s = w as u32 + 1;
                    m.indices.extend([k, k + s, k + 1, k + 1, k + s, k + s + 1]);
                }
            }
        }
        // 위에서 보이도록 뒤집는다
        let [a, d, c] = [0, 1, 2].map(|i| m.vertices[m.indices[i] as usize].position);
        let up = (d[2] - a[2]) * (c[0] - a[0]) - (d[0] - a[0]) * (c[2] - a[2]);
        if up < 0.0 {
            for t in m.indices.chunks_mut(3) {
                t.swap(0, 1);
            }
        }
        b.add_mesh("backdrop", m, hills, DMat4::IDENTITY, NONE);
    };
    let n = SPOKES / SECTORS;
    for s in 0..SECTORS {
        let f = |i: usize, j: usize| {
            let a = (s * n + i) as f64 / SPOKES as f64 * TAU;
            let r = rings[j];
            let (x, z) = (cos(a) * r, -300.0 + sin(a) * r);
            // 바다 쪽 점은 해안선으로 끌어온다. 물가는 아래의 띠가 그린다
            let [u, v] = unwarp(x, z);
            let [x, z] = if v > PROMENADE {
                warp(u, PROMENADE)
            } else {
                [x, z]
            };
            let low = if j == 0 || v > PROMENADE { 14.0 } else { 0.0 };
            [
                x,
                height(x, z, r, wide) - if v > PROMENADE { 0.6 } else { low },
                z,
            ]
        };
        grid(b, &f, n, rings.len() - 1);
    }
    // 도시 밖의 해안
    for side in [-1.0, 1.0] {
        for part in 0..6 {
            let f = |i: usize, j: usize| {
                let u = side * (2150.0 + 1250.0 * (f64::from(part) + i as f64 / 40.0));
                let v = PROMENADE - 240.0 + (SHORE + 320.0 - PROMENADE) * j as f64 / 28.0;
                let [x, z] = warp(u, v);
                let r = (x * x + (z + 300.0) * (z + 300.0)).sqrt();
                [x, height(x, z, r, wide) + 0.25, z]
            };
            grid(b, &f, 40, 28);
        }
    }
    for [cx, cz, h, w] in ISLES {
        let f = |i: usize, j: usize| {
            let a = i as f64 / 28.0 * TAU;
            let r = j as f64 / 9.0 * w * 1.7;
            let (x, z) = (cx + cos(a) * r, cz + sin(a) * r);
            let q = r / w;
            let rough = 0.75 + 0.5 * fbm(x / 160.0 + 3.0, z / 160.0);
            [x, h * (exp(-q * q * 1.6) * rough - 0.06), z]
        };
        grid(b, &f, 28, 9);
    }

    let ripple = b.tex_id("grass");
    let water = b.mat(Material {
        shader: Shader::Water,
        color: v4(hex("#1c4a58"), 1.0),
        roughness: 0.1,
        metalness: 0.1,
        textures: [None, None, Some(ripple), None],
        ..Default::default()
    });
    // 높은 전망대에서도 수평선까지 이어지게 멀리 한 장을 더 깐다
    for (w, d, y, from) in [
        (22000.0, 11000.0, 0.0, -100.0),
        (240_000.0, 200_000.0, -14.0, -80_000.0),
    ] {
        let mut plane = geom::plane(w, d);
        plane.rotate_x(-PI / 2.0);
        let at = DMat4::from_translation(v3(0.0, SEA + y, d * 0.5 + from));
        b.add_at("water", &plane, water, at, NONE);
    }
}
