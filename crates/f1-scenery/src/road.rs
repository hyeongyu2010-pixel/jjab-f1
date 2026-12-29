//! Road ribbon and terrain grid (`road`, `terrain`).

use f1_core::circuits::{Circuit, Trap};
use f1_core::jsmath::{self, hypot, sign, smooth};
use f1_core::track::{surf, Loc};

use crate::builder::*;
use crate::types::*;

const KERB: [(&str, [&str; 3]); 11] = [
    ("spa", ["#c4181a", "#f0f0ee", "#d8b21a"]),
    ("monza", ["#c4181a", "#f0f0ee", "#1c7a3e"]),
    ("silverstone", ["#c4181a", "#f0f0ee", "#4a7f3c"]),
    ("suzuka", ["#c4181a", "#f0f0ee", "#2f7d46"]),
    ("interlagos", ["#1d4fa0", "#f1efe6", "#d9b421"]),
    ("redbullring", ["#c4181a", "#f0f0ee", "#5a6066"]),
    ("cota", ["#b8202a", "#f0f0ee", "#23428f"]),
    ("zandvoort", ["#c4181a", "#f0f0ee", "#5a6066"]),
    ("barcelona", ["#c4181a", "#f0f0ee", "#3a8a4a"]),
    ("hungaroring", ["#c4181a", "#f0f0ee", "#2b8a52"]),
    ("montreal", ["#c4181a", "#f0f0ee", "#5a6066"]),
];

/// Material hook inputs shared by the road, terrain, rock and grass.
fn road_uniforms(b: &Builder, meta: &Circuit) -> [[f32; 4]; 8] {
    let t = b.t;
    let l = &meta.look;
    let kb = KERB.iter().find(|k| k.0 == t.id).unwrap_or(&KERB[0]).1;
    let pc = if meta.trap == Trap::Sand {
        turf(l.grass).map(|v| v * 0.74)
    } else {
        [0.17, 0.15, 0.07]
    };
    let dirt = l.dirt_c.unwrap_or([[0.3, 0.2, 0.1], [0.2, 0.12, 0.07]]);
    let p = t.pit;
    [
        v4(hex(kb[0]), p.off0),
        v4(hex(kb[1]), p.off1),
        v4(hex(kb[2]), p.a),
        v4(f3(turf(l.grass)), p.b),
        v4(f3(l.rocks), t.dirt),
        v4(f3(pc), 0.0),
        v4(f3(dirt[0]), 0.0),
        v4(f3(dirt[1]), 0.0),
    ]
}

/// Racing rubber darkness per sample.
pub fn rubber(b: &Builder, prof: &[f32]) -> Vec<f32> {
    let t = b.t;
    let n = t.n;
    (0..n)
        .map(|i| {
            let v = f64::from(prof[i]);
            let a = (f64::from(prof[(i + 8) % n]) - f64::from(prof[(i + n - 8) % n])) * v
                / (16.0 * t.ds);
            let ay = v * v * f64::from(t.lk[i]).abs();
            (0.34 + 0.5 * smooth(8.0, 34.0, hypot(jsmath::min(0.0, a), ay))) as f32
        })
        .collect()
}

pub fn road(b: &mut Builder, prof: &[f32]) {
    let t = b.t;
    let n = t.n;
    let rub = rubber(b, prof);
    let tx = [
        Some(b.tex_id("noise")),
        Some(b.tex_id("asphalt")),
        Some(b.tex_id("gravel")),
        Some(b.tex_id("grass")),
    ];
    let user = road_uniforms(b, t.meta);
    let mat = b.mat(Material {
        shader: Shader::Road,
        roughness: 0.85,
        textures: tx,
        user,
        ..Default::default()
    });
    const COLS: usize = 14;
    const STEP: usize = 60;
    let side = t.pit.side;
    let ap = [&b.g.ap[0], &b.g.ap[1]];
    let mut a = 0;
    while a < n {
        let m = STEP.min(n - a);
        let near = t.s_signed(a).abs() < 420.0 || t.s_signed((a + m) % n).abs() < 420.0;
        let mut mesh = Mesh::default();
        let mut cn = 0;
        let mut o = Loc::default();
        for r in 0..=m {
            let i = (a + r) % n;
            let f = |v: &[f32]| f64::from(v[i]);
            let (wl, wr, bl, br) = (f(&t.wl), f(&t.wr), f(&t.bl), f(&t.br));
            let (al, ar) = (f(ap[0]), f(ap[1]));
            let outer = |w: f64, bw: f64| -> [f64; 10] {
                let q = bw - w;
                [
                    0.0,
                    0.3,
                    0.9,
                    1.15,
                    1.5,
                    jsmath::min(2.6, q * 0.8),
                    jsmath::min(5.0, q * 0.86),
                    jsmath::min(9.0, q * 0.9),
                    if q * 0.55 > 9.0 {
                        q * 0.55
                    } else {
                        jsmath::min(9.5, q * 0.94)
                    },
                    q,
                ]
            };
            let sorted = |w: f64, bw: f64| {
                let mut v = outer(w, bw).map(|e| w + e);
                v.sort_by(f64::total_cmp);
                v
            };
            let (ol, or) = (sorted(wl, bl), sorted(wr, br));
            let sk = t.city.is_some()
                || t.cross.iter().any(|c| {
                    let q = i.abs_diff(c.up);
                    q.min(n - q) as f64 * t.ds < 50.0
                });
            let mut d: Vec<(f64, u8)> = Vec::with_capacity(40);
            d.push((bl + al + if sk { 0.02 } else { 3.6 }, 2));
            d.push((bl + al, 1));
            d.extend(ol.iter().rev().map(|&v| (v, 0)));
            d.extend((1..COLS).map(|k| (wl - (wl + wr) * k as f64 / COLS as f64, 0)));
            d.extend(or.iter().map(|&x| (-x, 0)));
            d.push((-(br + ar), 1));
            d.push((-(br + ar + if sk { 0.02 } else { 3.6 }), 2));
            cn = d.len();
            for &(d, ty) in &d {
                let bw = if d > 0.0 { bl } else { br };
                let dd = if ty != 0 { sign(d) * bw } else { d };
                t.at_into(i as f64, dd, &mut o);
                let mut y = o.y;
                let x = f(&t.px) + f(&t.tz) * d;
                let z = f(&t.pz) - f(&t.tx) * d;
                if ty == 2 {
                    y -= if sk { 1.5 } else { 3.4 };
                }
                let normal = if ty == 2 {
                    [0.3 * sign(d) * f(&t.tz), o.ny, -0.3 * sign(d) * f(&t.tx)]
                } else {
                    [o.nx, o.ny, o.nz]
                };
                let w = if d > 0.0 { wl } else { wr };
                let tr = if d > 0.0 { t.tl[i] } else { t.tr[i] };
                let s0 = t.s_signed(i);
                let pz =
                    near && (d > 0.0) == (side > 0.0) && s0 > t.pit.a - 60.0 && s0 < t.pit.b + 60.0;
                mesh.vertices.push(Vertex {
                    position: f3([x, y, z]),
                    normal: f3(normal),
                    uv: [0.0; 2],
                    color: [1.0; 4],
                });
                let s = f(&t.s) + if a + r >= n { t.len } else { 0.0 };
                let kerb = if d > 0.0 { &t.kerb_l } else { &t.kerb_r };
                let mud = t.rs.as_ref().map_or(0.0, |rs| match rs[i] {
                    surf::MUD => 1.0,
                    surf::SAND => 2.0,
                    _ => 0.0,
                });
                mesh.extra.push(Extra {
                    a: [
                        d as f32,
                        s as f32,
                        (d.abs() - w) as f32,
                        (d - f(&t.line)) as f32,
                    ],
                    b: [
                        kerb[i],
                        u8::from(tr == surf::GRAVEL).into(),
                        u8::from(tr == surf::RUNOFF || pz).into(),
                        if near { s0 as f32 } else { 9999.0 },
                    ],
                    c: [rub[i], u8::from((d > 0.0) == (side > 0.0)).into(), mud, 0.0],
                });
            }
            if r < m {
                let cn = cn as u32;
                for c in 0..cn - 1 {
                    let v = r as u32 * cn + c;
                    mesh.indices
                        .extend([v, v + 1, v + cn, v + 1, v + cn + 1, v + cn]);
                }
            }
        }
        debug_assert!(cn > 0);
        b.add_mesh("road", mesh, mat, glam::DMat4::IDENTITY, RECEIVE);
        a += STEP;
    }
}

pub fn terrain(b: &mut Builder) {
    let g = b.g;
    let (w, h) = (g.w, g.h);
    let mut dens = vec![0f32; w * h];
    for tree in g.trees.as_chunks::<6>().0 {
        let u = jsmath::round((f64::from(tree[0]) - g.x0) / g.c) as i64;
        let v = jsmath::round((f64::from(tree[2]) - g.z0) / g.c) as i64;
        for a in -1..=1 {
            for c in -1..=1 {
                let k = (v + c) * w as i64 + u + a;
                if k >= 0 && (k as usize) < w * h {
                    dens[k as usize] = (f64::from(dens[k as usize]) + 0.3) as f32;
                }
            }
        }
    }
    let road = b
        .materials
        .iter()
        .find(|m| m.shader == Shader::Road)
        .expect("road material")
        .clone();
    let mat = b.mat(Material {
        shader: Shader::Terrain,
        roughness: 0.97,
        textures: [road.textures[0], road.textures[3], None, None],
        user: road.user,
        ..Default::default()
    });
    const K: usize = 24;
    let height = |k: usize| f64::from(g.g[k]);
    for bb in (0..h - 1).step_by(K) {
        for a in (0..w - 1).step_by(K) {
            let cw = K.min(w - 1 - a);
            let ch = K.min(h - 1 - bb);
            let mut mesh = Mesh::default();
            for v in 0..=ch {
                for u in 0..=cw {
                    let (i, j) = (a + u, bb + v);
                    let k = j * w + i;
                    let l = height(j * w + i.saturating_sub(1));
                    let r = height(j * w + (w - 1).min(i + 1));
                    let top = height(j.saturating_sub(1) * w + i);
                    let bottom = height((h - 1).min(j + 1) * w + i);
                    let (nx, nz) = (l - r, top - bottom);
                    let q = jsmath::hypot3(nx, 2.0 * g.c, nz);
                    mesh.vertices.push(Vertex {
                        position: f3([g.x0 + i as f64 * g.c, height(k), g.z0 + j as f64 * g.c]),
                        normal: f3([nx / q, 2.0 * g.c / q, nz / q]),
                        uv: [0.0; 2],
                        color: [1.0; 4],
                    });
                    mesh.extra.push(Extra {
                        a: [dens[k], 0.0, 0.0, 0.0],
                        ..Default::default()
                    });
                    if u < cw && v < ch {
                        let e = (v * (cw + 1) + u) as u32;
                        let s = cw as u32 + 1;
                        mesh.indices
                            .extend([e, e + s, e + 1, e + 1, e + s, e + s + 1]);
                    }
                }
            }
            b.add_mesh("terrain", mesh, mat, glam::DMat4::IDENTITY, RECEIVE);
        }
    }
}
