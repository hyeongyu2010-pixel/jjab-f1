//! 도심 바깥의 볼거리: 해변의 큰 바퀴, 해온대교의 주탑, 로터리, 길가의 숲과 안내판.

use f1_core::city::furniture::{pylons, PYLON_H, WHEEL, WHEEL_R};
use f1_core::city::{heading, land, unwarp, warp};
use f1_core::jsmath::{cos, hypot, sin, Lcg};
use f1_core::terrain::fbm;
use f1_gen::geom::{self, merge, v3, Geo};
use f1_gen::paint::{Canvas, TextAlign, TextBaseline};
use glam::{DMat4, DVec3};
use std::f64::consts::TAU;

use super::props::Set;
use super::signs::{board, Board};
use super::{Layer, Site};
use crate::builder::*;
use crate::canvas::finish;
use crate::prims::{self, bx, cylinder_ex, moved};
use crate::types::*;

pub(super) fn landmarks(b: &mut Builder, s: &Site) {
    if s.race.is_some() {
        return;
    }
    wheel(b);
    bridge(b, s);
    rounds(b, s);
    signs(b, s);
}

/// 두 점을 잇는 네모난 막대.
pub(super) fn rod(m: &mut Mesh, a: DVec3, b: DVec3, r: f64, c: [f32; 3]) {
    let d = (b - a).normalize_or(DVec3::Y);
    let side = d
        .cross(if d.y.abs() > 0.9 { DVec3::X } else { DVec3::Y })
        .normalize()
        * r;
    let up = side.cross(d).normalize() * r;
    let k = [side + up, up - side, -side - up, side - up];
    for i in 0..4 {
        let (p, q) = (k[i], k[(i + 1) % 4]);
        m.face([a + p, a + q, b + q, b + p].map(|v| [v.x, v.y, v.z]), c);
    }
}

/// 천천히 도는 큰 바퀴.
fn wheel(b: &mut Builder) {
    let [u, v] = WHEEL;
    let [x, z] = warp(u, v);
    let y = land(x, z, v)[0];
    let group = DMat4::from_rotation_translation(prims::yaw(-heading(u, v)), v3(x, y, z));
    let white = b.std(hex("#eef0f0"), 0.45, 0.2);
    let glow = b.mat(Material {
        color: [0.6, 0.85, 1.0, 1.0],
        shader: Shader::Glow,
        user: super::glow(5.0, 0.0),
        emissive: [0.35, 0.75, 1.1],
        ..Default::default()
    });
    const CABINS: usize = 28;
    let mut frame: Vec<Geo> = Vec::new();
    for s in [-1.9, 1.9] {
        for (r, t) in [(WHEEL_R, 0.3), (WHEEL_R - 3.0, 0.16)] {
            let ring = geom::torus(r, t, 6, 84, TAU);
            frame.push(moved(ring, 0.0, 0.0, s));
        }
    }
    let mut hub = cylinder_ex(1.8, 1.8, 7.0, 20, 1, false);
    hub.rotate_x(TAU / 4.0);
    frame.push(hub);
    let colours = ["#e2574c", "#f1c232", "#2f9ac4", "#3fae7a"];
    let mut cabins: Vec<Vec<Geo>> = vec![Vec::new(); colours.len()];
    let cabin = geom::sphere(1.75, 14, 10);
    for k in 0..CABINS {
        let a = k as f64 / CABINS as f64 * TAU;
        for s in [-1.9, 1.9] {
            let mut spoke = bx(0.1, WHEEL_R, 0.1, 0.0, WHEEL_R / 2.0, s);
            spoke.rotate_z(a);
            frame.push(spoke);
        }
        let mut tie = bx(0.12, 3.0, 0.12, 0.0, WHEEL_R - 1.5, 0.0);
        tie.rotate_z(a + TAU / CABINS as f64 * 0.5);
        frame.push(tie);
        let at = WHEEL_R + 2.1;
        cabins[k % colours.len()].push(moved(cabin.clone(), cos(a) * at, sin(a) * at, 0.0));
    }
    let top = WHEEL_R + 7.0;
    let hub = group * DMat4::from_translation(v3(0.0, top, 0.0));
    let first = b.chunks.len();
    b.add_at("wheel", &merge(frame), white, hub, CAST);
    b.add_at(
        "wheel",
        &geom::torus(WHEEL_R + 0.4, 0.12, 4, 84, TAU),
        glow,
        hub,
        NONE,
    );
    for (c, parts) in colours.iter().zip(cabins) {
        let m = b.std(hex(c), 0.3, 0.0);
        b.add_at("wheel", &merge(parts), m, hub, CAST);
    }
    for chunk in &mut b.chunks[first..] {
        chunk.anim = Anim::Wheel;
    }
    let mut legs = Mesh::default();
    let pale = hex("#e6e9ea");
    for q in [-1.0, 1.0] {
        for s in [-1.0, 1.0] {
            rod(
                &mut legs,
                v3(q * 15.0, -2.0, s * 4.2),
                v3(0.0, top, s * 3.4),
                0.55,
                pale,
            );
        }
        rod(
            &mut legs,
            v3(q * 9.6, 14.0, -4.0),
            v3(q * 9.6, 14.0, 4.0),
            0.25,
            pale,
        );
    }
    let vc = b.shared.vc;
    b.add_mesh("wheellegs", legs, vc, group, BOTH);
    // 승강장
    let deck = merge([
        super::props::part("#8a7355", bx(26.0, 0.5, 13.0, 0.0, 0.35, 0.0)),
        super::props::part("#2f9ac4", bx(5.0, 2.6, 3.0, 9.0, 1.9, 4.4)),
        super::props::part("#f4f1e6", bx(5.6, 0.25, 3.8, 9.0, 3.3, 4.4)),
    ]);
    b.add_at("wheeldeck", &deck, vc, group, BOTH);
}

/// 해온대교의 주탑과 케이블.
fn bridge(b: &mut Builder, s: &Site) {
    let Some((n, at)) = pylons(s.city) else {
        return;
    };
    let t = &s.city.strips[n];
    let mut m = Mesh::default();
    let (white, wire) = (hex("#e9ebea"), hex("#cfd6d9"));
    for i in at {
        let foot = |d: f64, y: f64| {
            let p = t.side(i, d);
            v3(p[0], y, p[2])
        };
        let y = t.p[i][1];
        let top = y + PYLON_H;
        let half = t.half + 1.6;
        for sg in [-1.0, 1.0] {
            rod(
                &mut m,
                foot(sg * half, -5.0),
                foot(sg * half, y + 16.0),
                1.15,
                white,
            );
            rod(
                &mut m,
                foot(sg * half, y + 16.0),
                foot(sg * 2.6, top),
                0.95,
                white,
            );
            for k in 1..=8 {
                let f = f64::from(k) / 8.0;
                let high = foot(sg * 3.4, top - 3.0 - 13.0 * (1.0 - f));
                for way in [-1i32, 1] {
                    let j = i as i32 + way * (2 + (k * 9) / 4);
                    if j < 1 || j as usize >= t.len() - 1 {
                        continue;
                    }
                    let q = t.side(j as usize, sg * (t.half + 0.25));
                    rod(&mut m, v3(q[0], q[1] + 0.4, q[2]), high, 0.055, wire);
                }
            }
        }
        rod(
            &mut m,
            foot(-half, y + 16.0),
            foot(half, y + 16.0),
            0.8,
            white,
        );
        rod(
            &mut m,
            foot(-half, y - 1.6),
            foot(half, y - 1.6),
            1.0,
            white,
        );
        rod(&mut m, foot(-3.2, top), foot(3.2, top), 0.9, white);
    }
    let vc = b.shared.vc;
    b.add_mesh("bridge", m, vc, DMat4::IDENTITY, BOTH);
}

/// 해안 로터리의 꽃밭과 고리 조형물.
fn rounds(b: &mut Builder, s: &Site) {
    let gold = b.std(hex("#d9a441"), 0.25, 0.7);
    let mut base = vec![
        super::props::part(
            "#bdb6a8",
            moved(cylinder_ex(9.0, 9.2, 1.6, 40, 1, false), 0.0, 0.2, 0.0),
        ),
        super::props::part(
            "#4c7a45",
            moved(cylinder_ex(8.5, 8.5, 0.1, 40, 1, false), 0.0, 1.03, 0.0),
        ),
        super::props::part(
            "#8f8a80",
            moved(cylinder_ex(1.6, 2.2, 1.6, 20, 1, false), 0.0, 1.6, 0.0),
        ),
    ];
    let mut rng = Lcg(512);
    for k in 0..220 {
        let mut r = |a: f64, b: f64| a + (b - a) * rng.next_f64();
        let (a, d, h) = (r(0.0, TAU), r(3.4, 8.2), r(0.25, 0.55));
        let c = ["#d9486a", "#f1c232", "#e9e4f0", "#55843f", "#8a5bc4"][k % 5];
        base.push(super::props::part(
            c,
            bx(h, h, h, cos(a) * d, 1.0 + h * 0.5, sin(a) * d),
        ));
    }
    let base = merge(base);
    let mut rings = Vec::new();
    for (r, turn) in [(5.2, 0.0), (4.3, 1.05), (3.4, 2.1)] {
        let mut g = geom::torus(r, 0.22, 10, 60, TAU);
        g.rotate_y(turn);
        rings.push(moved(g, 0.0, 7.4, 0.0));
    }
    let rings = merge(rings);
    let vc = b.shared.vc;
    for r in s.city.outer.rounds.iter().filter(|r| r.r < 50.0) {
        let y = s.street_y(r.c[0], r.c[1])[0];
        let at = DMat4::from_translation(v3(r.c[0], y, r.c[1]));
        b.add_at("round", &base, vc, at, BOTH);
        b.add_at("round", &rings, gold, at, CAST);
    }
}

/// 도심 바깥 들판의 나무 자리: `(자리, 크기, 난수)`.
pub(super) fn woods(
    s: &Site,
    dens: f64,
    mut put: impl FnMut(&mut Set, DVec3, f64, f64),
    set: &mut Set,
) {
    if s.race.is_some() {
        return;
    }
    let mut rng = Lcg(0xf0_2e57);
    for _ in 0..(26000.0 * dens) as usize {
        let (a, r, q) = (rng.next_f64() * TAU, rng.next_f64(), rng.next_f64());
        let d = 3900.0 * r.sqrt();
        let (x, z) = (cos(a) * d, -300.0 + sin(a) * d);
        let [u, v] = unwarp(x, z);
        let inside = u.abs() < 1462.0 && v > -982.0;
        let water = u > 1540.0 && u < 1680.0 && v > -240.0;
        if inside || water || v > 440.0 || fbm(x / 210.0 + 4.0, z / 210.0) < 0.5 {
            continue;
        }
        if s.city.circuits.iter().any(|c| c.depth(x, z) > -12.0)
            || s.city.strips_at(x, z, 5.0).next().is_some()
            || s.city
                .outer
                .rounds
                .iter()
                .any(|k| hypot(k.c[0] - x, k.c[1] - z) < k.r + 14.0)
        {
            continue;
        }
        let y = s.street_y(x, z)[0];
        put(set, v3(x, y - 0.1, z), 0.8 + 0.6 * q, q);
    }
}

const GUIDES: [(&str, &str); 4] = [
    ("서해온 나들목", "서쪽 도심 · 스즈카 서킷"),
    ("북해온 나들목", "은하 도심 · 몬차 · 스파 · 실버스톤"),
    ("동해온 나들목", "북항 · 서킷 오브 디 아메리카스"),
    ("해안 로터리", "노을 해변 · 해온대교"),
];

fn guides() -> Texture {
    let mut g = Canvas::new(1024, 1024);
    for (i, (name, sub)) in GUIDES.iter().enumerate() {
        let y = i as f64 * 256.0;
        g.fill_style("#0f6b46");
        g.fill_rect(0.0, y, 1024.0, 256.0);
        g.stroke_style("#f4f6f4");
        g.line_width(8.0);
        g.begin_path();
        g.round_rect(14.0, y + 14.0, 996.0, 228.0, 20.0);
        g.stroke();
        g.fill_style("#ffffff");
        g.text_align(TextAlign::Left);
        g.text_baseline(TextBaseline::Middle);
        g.font(800, 88.0, false);
        g.fill_text(name, 52.0, y + 92.0, Some(700.0));
        g.font(600, 46.0, false);
        g.fill_text(sub, 54.0, y + 184.0, Some(720.0));
        // 오른쪽 위로 빠지는 화살표
        g.line_width(20.0);
        g.begin_path();
        g.move_to(840.0, y + 200.0);
        g.line_to(940.0, y + 76.0);
        g.stroke();
        g.begin_path();
        g.move_to(868.0, y + 74.0);
        g.line_to(946.0, y + 68.0);
        g.line_to(952.0, y + 146.0);
        g.stroke();
    }
    finish("guides", g, false, 8)
}

/// 순환 고속도로의 나들목 안내판.
fn signs(b: &mut Builder, s: &Site) {
    let mut l = Layer::default();
    let mut frame = Mesh::default();
    let steel = hex("#8d979e");
    let inner = s.city.strips.iter().filter(|t| t.name == "순환 고속도로");
    for t in inner {
        let mut put = |i: usize, row: usize| {
            let i = i.min(t.len() - 2);
            let y = t.p[i][1];
            let at = |d: f64, h: f64| {
                let p = t.side(i, d);
                v3(p[0], y + h, p[2])
            };
            let v = 1.0 - row as f64 * 0.25;
            let f = |d: f64| {
                let p = t.side(i, d);
                [p[0] - t.t[i][0] * 0.3, p[2] - t.t[i][1] * 0.3]
            };
            let q = Board {
                a: f(4.4),
                b: f(-4.4),
                y0: y + 5.6,
                y1: y + 7.8,
                uv: [0.0, v - 0.25, 1.0, v],
            };
            board(l.at(q.a[0], q.a[1]), &q, 0.1);
            let e = t.half + 0.7;
            for d in [-e, e] {
                rod(&mut frame, at(d, -0.5), at(d, 8.0), 0.16, steel);
            }
            for h in [5.9, 7.5] {
                rod(&mut frame, at(-e, h), at(e, h), 0.12, steel);
            }
        };
        for (row, (name, _)) in GUIDES.iter().enumerate() {
            let Some(r) = s.city.outer.rounds.iter().find(|r| r.name == *name) else {
                put(t.len() - 60, row);
                continue;
            };
            let d = |i: usize| hypot(t.p[i][0] - r.c[0], t.p[i][2] - r.c[1]);
            let near = (0..t.len()).min_by(|&a, &b| d(a).total_cmp(&d(b)));
            put(near.unwrap_or(0).saturating_sub(108), row);
        }
    }
    let tex = b.tex(guides());
    let m = b.mapped(tex, 0.5, false);
    l.flush(b, "guides", m, CAST);
    let vc = b.shared.vc;
    b.add_mesh("guides", frame, vc, DMat4::IDENTITY, CAST);
}
