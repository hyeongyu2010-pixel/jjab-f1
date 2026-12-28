//! `stands`: grandstands, roofs and the instanced crowd.

use f1_core::jsmath;
use f1_core::track::hash;
use f1_gen::geom::{self, merge, unit, v3, DQuat, DVec3, Geo};
use glam::{DMat4, DVec4};

use crate::builder::*;
use crate::prims::{self, apply, bx, cylinder_ex, moved, sphere_cap};
use crate::strip::{sweep, Sweep};
use crate::types::*;

const CROWD: [&str; 16] = [
    "#c9c9c6", "#8e2620", "#25365e", "#1b1c1f", "#26282c", "#c08a2a", "#3c5a49", "#b5572a",
    "#76828e", "#dcdcd8", "#4b5563", "#9fa4a8", "#5b2a36", "#2d3f55", "#e4e3de", "#30343a",
];
const SEATS: [&str; 4] = ["#23467f", "#b3281f", "#4a5057", "#1d6b57"];

/// Body part geometry: white, with the part id in `aF`.
fn part(g: Geo, f: f32) -> Geo {
    let mut g = prims::painted(g, [1.0; 3]).to_non_indexed();
    g.fill("aF", f);
    g
}

fn scaled(mut g: Geo, x: f64, y: f64, z: f64) -> Geo {
    g.scale(x, y, z);
    g
}

/// Tessellation of `person_hi`. Coarser ones keep every part in place, so the
/// pose, the raised arms and the colours by part survive.
struct Detail {
    torso: (usize, usize),
    shoulders: (usize, usize),
    neck: usize,
    head: (usize, usize),
    cap: (usize, usize),
    limb: usize,
    hands: bool,
}

/// The original's.
const FULL: Detail = Detail {
    torso: (9, 2),
    shoulders: (8, 6),
    neck: 6,
    head: (9, 7),
    cap: (9, 5),
    limb: 6,
    hands: true,
};
/// Within 0.7 pixels of `FULL` below 20 pixels a metre.
const MIDDLE: Detail = Detail {
    torso: (5, 1),
    shoulders: (5, 3),
    neck: 3,
    head: (6, 4),
    cap: (6, 2),
    limb: 4,
    hands: false,
};
/// Within half a pixel below 8 pixels a metre.
const DISTANT: Detail = Detail {
    torso: (4, 1),
    shoulders: (4, 2),
    neck: 0,
    head: (4, 3),
    cap: (4, 2),
    limb: 3,
    hands: false,
};

/// Radius factor giving an n-sided prism the mean width of an m-sided one.
fn widen(n: usize, m: usize) -> f64 {
    let width = |n: usize| n as f64 * (std::f64::consts::PI / n as f64).sin();
    width(m) / width(n)
}

/// `personHi`: seated, with shoulders, neck, head and knees.
fn person_hi(d: &Detail) -> Vec<Geo> {
    let limb = |a: [f64; 3], b: [f64; 3], r0: f64, r1: f64, f: f32, n: usize, k: f64| {
        let (a, b) = (DVec3::from(a), DVec3::from(b));
        let along = b - a;
        let g = moved(
            cylinder_ex(r1 * k, r0 * k, along.length(), n, 1, false),
            0.0,
            along.length() / 2.0,
            0.0,
        );
        let q = DQuat::from_rotation_arc(v3(0.0, 1.0, 0.0), unit(along));
        part(apply(g, &DMat4::from_rotation_translation(q, a)), f)
    };
    let seg = |a, b, r0, r1, f| limb(a, b, r0, r1, f, d.limb, widen(d.limb, 6));
    let ball = |p: [f64; 3], r: f64, s: [f64; 3], f: f32, (a, b): (usize, usize), of: usize| {
        let g = scaled(geom::sphere(r * widen(a, of), a, b), s[0], s[1], s[2]);
        part(moved(g, p[0], p[1], p[2]), f)
    };
    let (n, rows) = d.torso;
    let k = widen(n, 9);
    let mut torso = scaled(
        cylinder_ex(0.185 * k, 0.15 * k, 0.46, n, rows, false),
        1.0,
        1.0,
        0.62,
    );
    torso.translate(0.0, 0.27, 0.02);
    let (n, rows) = d.cap;
    let r = 0.108 * widen(n, 9);
    let mut cap = scaled(sphere_cap(r, n, rows, 6.3, 1.45), 0.9, 1.14, 1.04);
    cap.rotate_x(-0.22);
    cap.translate(0.0, 0.755, 0.008);
    let mut g = vec![
        part(torso, 0.0),
        ball(
            [0.0, 0.5, 0.02],
            0.19,
            [1.02, 0.42, 0.6],
            0.0,
            d.shoulders,
            8,
        ),
        ball([0.0, 0.74, -0.01], 0.1, [0.86, 1.16, 1.0], 1.0, d.head, 9),
        part(cap, 2.0),
    ];
    if d.neck > 0 {
        let (a, b) = ([0.0, 0.5, 0.02], [0.0, 0.64, 0.0]);
        g.push(limb(a, b, 0.055, 0.05, 1.0, d.neck, widen(d.neck, 6)));
    }
    for s in [-1.0, 1.0] {
        g.push(seg(
            [s * 0.2, 0.5, 0.02],
            [s * 0.245, 0.24, -0.02],
            0.058,
            0.046,
            4.0,
        ));
        g.push(seg(
            [s * 0.245, 0.24, -0.02],
            [s * 0.13, 0.13, -0.25],
            0.043,
            0.036,
            5.0,
        ));
        if d.hands {
            g.push(ball(
                [s * 0.12, 0.13, -0.27],
                0.042,
                [1.0, 0.8, 1.2],
                5.0,
                (5, 4),
                5,
            ));
        }
        g.push(seg(
            [s * 0.085, 0.05, 0.02],
            [s * 0.11, 0.09, -0.4],
            0.085,
            0.066,
            3.0,
        ));
        g.push(seg(
            [s * 0.11, 0.09, -0.4],
            [s * 0.11, -0.33, -0.38],
            0.058,
            0.045,
            3.0,
        ));
    }
    g
}

fn person_low() -> Vec<Geo> {
    let mut body = scaled(prims::capsule(0.17, 0.3, 3, 7), 1.15, 1.0, 0.75);
    body.translate(0.0, 0.32, 0.0);
    let mut head = scaled(geom::sphere(0.105, 7, 6), 0.92, 1.15, 1.0);
    head.translate(0.0, 0.73, 0.0);
    let mut cap = scaled(sphere_cap(0.112, 7, 4, 6.3, 1.5), 0.95, 1.12, 1.03);
    cap.translate(0.0, 0.75, 0.008);
    let arm = |angle: f64, x: f64| {
        let mut g = prims::capsule(0.05, 0.34, 2, 5);
        g.rotate_z(angle);
        g.translate(x, 0.33, -0.04);
        part(g, 0.0)
    };
    vec![
        part(body, 0.0),
        part(head, 1.0),
        part(cap, 2.0),
        arm(0.32, -0.25),
        arm(-0.32, 0.25),
        part(bx(0.34, 0.13, 0.42, 0.0, 0.04, -0.2), 3.0),
    ]
}

pub fn stands(b: &mut Builder) {
    let t = b.t;
    let g = b.g;
    let n = t.n;
    let person = merge(if b.q.person_detail {
        person_hi(&FULL)
    } else {
        person_low()
    });
    let crowd = b.mat(Material {
        shader: Shader::Crowd,
        roughness: 0.9,
        ..Default::default()
    });
    let roof_c = hex("#e4e5e3");
    let roof = b.mat(Material {
        color: v4(roof_c, 1.0),
        roughness: 0.5,
        metalness: 0.2,
        double_sided: true,
        ..Default::default()
    });
    let seats = SEATS.map(|c| {
        let c = hex(c);
        b.mat(Material {
            color: v4(c, 1.0),
            roughness: 0.6,
            double_sided: true,
            ..Default::default()
        })
    });
    let palette = CROWD.map(hex);
    let (conc, metal) = (b.shared.conc, b.shared.metal);
    let column = cylinder_ex(0.2, 0.24, 1.0, 8, 1, false);
    let mut columns = Vec::new();

    for (si, s) in g.stands.iter().enumerate() {
        let rows = jsmath::round(s.dep / 0.85) as usize;
        let rh = s.hh / rows as f64;
        let st = 3;
        let mut prof = vec![[s.off, -0.3], [s.off, 1.2]];
        for r in 0..rows {
            let x = s.off + r as f64 * 0.85 + 0.85;
            prof.push([x, 1.2 + r as f64 * rh]);
            prof.push([x, 1.2 + (r + 1) as f64 * rh]);
        }
        prof.push([s.off + s.dep + 1.2, 1.2 + rows as f64 * rh]);
        prof.push([s.off + s.dep + 1.2, -2.0]);
        let span = (s.i0, s.m, s.sg);
        let flat = Sweep {
            step: st,
            flat: true,
            ..Sweep::default()
        };
        b.strip("stand", span, &prof, conc, true, flat);
        // Seat backs.
        let backs: Vec<Geo> = (0..rows)
            .map(|r| {
                let r = r as f64;
                let prof = [
                    [s.off + r * 0.85 + 0.42, 1.55 + r * rh],
                    [s.off + r * 0.85 + 0.5, 1.98 + r * rh],
                ];
                let o = Sweep {
                    step: st,
                    ..Sweep::default()
                };
                sweep(b, s.i0, s.m, s.sg, &prof, o)
            })
            .collect();
        b.add_merged("seats", backs, seats[si % 4], RECEIVE);

        let edge = if s.sg > 0.0 { &t.bl } else { &t.br };
        // Side walls.
        for e in [0, s.m] {
            let i = (s.i0 + e) % n;
            let bar = f64::from(edge[i]);
            let hb = t.at(i as f64, s.sg * bar).y;
            let shape = [
                [s.off, -2.0],
                [s.off, 1.3],
                [s.off + s.dep, 1.4 + s.hh],
                [s.off + s.dep + 1.2, 1.4 + s.hh],
                [s.off + s.dep + 1.2, -2.0],
            ];
            let (tx, tz) = (f64::from(t.tx[i]), f64::from(t.tz[i]));
            let m = DMat4::from_cols(
                DVec4::new(tz * s.sg, 0.0, -tx * s.sg, 0.0),
                DVec4::Y,
                DVec4::new(tx * s.sg, 0.0, tz * s.sg, 0.0),
                DVec4::new(
                    f64::from(t.px[i]) + tz * s.sg * bar,
                    hb,
                    f64::from(t.pz[i]) - tx * s.sg * bar,
                    1.0,
                ),
            );
            let wall = apply(geom::extrude(&shape, 0.2, None), &m);
            b.add("standwall", &wall, conc, CAST);
        }
        if s.roof {
            let h = s.hh + 5.2;
            let prof = [
                [s.off - 1.5, h + 1.3],
                [s.off + s.dep * 0.5, h + 0.7],
                [s.off + s.dep + 2.0, h],
                [s.off + s.dep + 2.0, h - 0.5],
                [s.off - 1.5, h + 0.8],
                [s.off - 1.5, h + 1.3],
            ];
            b.strip("roof", span, &prof, roof, true, flat);
            for q in (3..s.m).step_by(8) {
                let i = (s.i0 + q) % n;
                let bar = f64::from(edge[i]);
                let d = s.sg * (bar + s.off + s.dep + 0.4);
                let hb = t.at(i as f64, s.sg * bar).y;
                let p = DVec3::new(
                    f64::from(t.px[i]) + f64::from(t.tz[i]) * d,
                    hb + h / 2.0,
                    f64::from(t.pz[i]) - f64::from(t.tx[i]) * d,
                );
                columns.push(Instance::new(prims::trs(
                    p,
                    DQuat::IDENTITY,
                    v3(1.0, h, 1.0),
                )));
            }
        }

        // Spectators.
        let per = (s.m as f64 * t.ds / 0.62).floor() as usize;
        let thr = jsmath::min(1.0, 0.82 * b.q.crowd);
        let max = jsmath::round(per as f64 * rows as f64 * thr) as usize;
        let mut people = Vec::with_capacity(max);
        'rows: for r in 0..rows {
            let rf = r as f64;
            for c in 0..per {
                if people.len() >= max {
                    break 'rows;
                }
                let cf = c as f64;
                if hash(cf * 7.7 + rf * 131.0 + s.i0 as f64) > thr {
                    continue;
                }
                let fi = s.i0 as f64 + (cf + 0.5) * 0.62 / t.ds;
                let i = fi.floor() as usize % n;
                let f = fi % 1.0;
                let j = (i + 1) % n;
                let lerp = |a: &[f32]| f64::from(a[i]) + (f64::from(a[j]) - f64::from(a[i])) * f;
                let d = s.sg * (lerp(edge) + s.off + rf * 0.85 + 0.3);
                let hb = lerp(&t.py) + g.edge_y(t, i, s.sg);
                let (tx, tz) = (f64::from(t.tx[i]), f64::from(t.tz[i]));
                let yaw = jsmath::atan2(tz * s.sg, -tx * s.sg) + (hash(cf + rf * 9.0) - 0.5) * 0.5;
                let size = 0.92 + hash(cf * 3.0 + rf) * 0.2;
                let p = DVec3::new(
                    lerp(&t.px) + tz * d,
                    hb + 1.22 + rf * rh + 0.36,
                    lerp(&t.pz) - tx * d,
                );
                let pick = (hash(cf * 1.3 + rf * 17.1) * palette.len() as f64).floor() as usize;
                let v = f64::from(p.x as f32) * 3.17 + f64::from(p.z as f32) * 7.31;
                people.push(Instance {
                    transform: prims::trs(p, prims::yaw(yaw), DVec3::splat(size)),
                    color: v4(palette[pick], 1.0),
                    param: [(v - v.floor()) as f32, 0.0, 0.0, 0.0],
                });
            }
        }
        let seated = people.len();
        b.instanced("crowd", &person, crowd, people, NONE);
        if seated > 0 && b.q.person_detail {
            let group = b.groups.last_mut().expect("crowd");
            group.coarser = [(MIDDLE, 20.0), (DISTANT, 8.0)]
                .map(|(d, pixels)| (mesh_of(&merge(person_hi(&d))), pixels))
                .into();
        }
    }
    b.instanced("columns", &column, metal, columns, CAST);
}
