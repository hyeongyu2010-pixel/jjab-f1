//! 도시 둘레의 서킷: 멀리서 보이는 대역과 진입로의 문.
//! 서킷 자체의 장면은 [`crate::build`]가 따로 만들고, 가까워지면 불러온다.

use f1_core::city::plots::{Placed, ROAD_HALF};
use f1_core::jsmath::hypot3;
use f1_gen::geom::v3;
use f1_gen::paint::{Canvas, TextAlign, TextBaseline};
use glam::DMat4;

use super::ground::{kind, material};
use super::landmarks::rod;
use super::signs::{board, Board};
use super::{Layer, Site, P};
use crate::builder::*;
use crate::canvas::finish;
use crate::types::*;

pub(super) fn plots(b: &mut Builder, s: &Site) {
    if s.race.is_some() {
        return;
    }
    let mat = material(b);
    for (k, c) in s.city.circuits.iter().enumerate() {
        let from = b.chunks.len();
        for mesh in [land(c), ribbon(c)] {
            b.add_mesh("standin", mesh, mat, DMat4::IDENTITY, RECEIVE);
        }
        for q in &mut b.chunks[from..] {
            q.anim = Anim::StandIn(k as u8);
        }
    }
    gates(b, s);
}

/// 거칠게 나눈 땅.
fn land(c: &Placed) -> Mesh {
    const STEP: usize = 4;
    let g = &c.terrain;
    let axis = |n: usize| -> Vec<usize> {
        let mut v: Vec<usize> = (0..n - 1).step_by(STEP).collect();
        v.push(n - 1);
        v
    };
    let (us, vs) = (axis(g.w), axis(g.h));
    let at = |i: usize, j: usize| f64::from(g.g[j * g.w + i]);
    let mut m = Mesh::default();
    for (b, &j) in vs.iter().enumerate() {
        for (a, &i) in us.iter().enumerate() {
            let (l, r) = (at(i.saturating_sub(1), j), at((i + 1).min(g.w - 1), j));
            let (t, d) = (at(i, j.saturating_sub(1)), at(i, (j + 1).min(g.h - 1)));
            let n = [l - r, 2.0 * g.c, t - d];
            let q = hypot3(n[0], n[1], n[2]);
            m.point(P {
                p: [g.x0 + i as f64 * g.c, at(i, j), g.z0 + j as f64 * g.c],
                n: n.map(|v| v / q),
                x: Extra {
                    a: [0.0, 0.0, 0.0, kind::GRASS],
                    ..Default::default()
                },
                ..P::default()
            });
            if a + 1 < us.len() && b + 1 < vs.len() {
                let e = (b * us.len() + a) as u32;
                let s = us.len() as u32;
                m.indices.extend([e, e + s, e + 1, e + 1, e + s, e + s + 1]);
            }
        }
    }
    m
}

/// 포장만 그린 길.
fn ribbon(c: &Placed) -> Mesh {
    const STEP: usize = 5;
    let t = &c.track;
    let mut m = Mesh::default();
    let at = |i: usize| {
        [t.wl[i], -t.wr[i]].map(|d| {
            let o = t.at(i as f64, f64::from(d));
            P {
                // 거친 땅에 묻히지 않게 띄운다
                p: [o.x, o.y + 0.8, o.z],
                n: [o.nx, o.ny, o.nz],
                x: Extra {
                    a: [0.0, 0.0, 0.0, kind::PLAIN],
                    ..Default::default()
                },
                ..P::default()
            }
        })
    };
    for i in (0..t.n).step_by(STEP) {
        let ([a, b], [d, e]) = (at(i), at((i + STEP) % t.n));
        m.quad([a, b, e, d]);
    }
    m
}

fn names(list: &[Placed]) -> Texture {
    let h = 160.0;
    let mut g = Canvas::new(1024, (h as u32) * list.len() as u32);
    for (i, c) in list.iter().enumerate() {
        let y = i as f64 * h;
        g.fill_style("#16191c");
        g.fill_rect(0.0, y, 1024.0, h);
        g.fill_style("#e10600");
        g.fill_rect(0.0, y + h - 14.0, 1024.0, 14.0);
        g.fill_style("#ffffff");
        g.text_align(TextAlign::Center);
        g.text_baseline(TextBaseline::Middle);
        g.font(900, 92.0, false);
        let name = format!("{} 서킷", c.track.meta.name);
        g.fill_text(&name, 512.0, y + 74.0, Some(960.0));
    }
    finish("gatenames", g, false, 8)
}

/// 진입로 양 끝의 이름판.
fn gates(b: &mut Builder, s: &Site) {
    let list = &s.city.circuits;
    if list.is_empty() {
        return;
    }
    let (mut l, mut frame) = (Layer::default(), Mesh::default());
    let steel = hex("#c9ced2");
    for (k, c) in list.iter().enumerate() {
        let r = &c.road;
        let last = r.len() - 1;
        for i in [12.min(last - 1), last.saturating_sub(9).max(1)] {
            let (p, a, e) = (r[i], r[i - 1], r[i + 1]);
            let (tx, tz) = (e[0] - a[0], e[2] - a[2]);
            let q = f1_core::jsmath::hypot(tx, tz);
            let (tx, tz) = (tx / q, tz / q);
            let side = |d: f64, h: f64| v3(p[0] + tz * d, p[1] + h, p[2] - tx * d);
            let v = |k: usize| 1.0 - k as f64 / list.len() as f64;
            // 들어가는 쪽과 나오는 쪽에서 모두 읽힌다
            for way in [1.0, -1.0] {
                let f = |d: f64| {
                    let o = side(d * way, 0.0);
                    [o.x - tx * 0.35 * way, o.z - tz * 0.35 * way]
                };
                let q = Board {
                    a: f(5.6),
                    b: f(-5.6),
                    y0: p[1] + 5.3,
                    y1: p[1] + 7.05,
                    uv: [0.0, v(k + 1), 1.0, v(k)],
                };
                board(l.at(q.a[0], q.a[1]), &q, 0.05);
            }
            let e = ROAD_HALF + 1.2;
            for d in [-e, e] {
                rod(&mut frame, side(d, -1.0), side(d, 7.4), 0.24, steel);
            }
            for h in [5.2, 7.2] {
                rod(&mut frame, side(-e, h), side(e, h), 0.16, steel);
            }
        }
    }
    let tex = b.tex(names(list));
    let m = b.mapped(tex, 0.5, false);
    l.flush(b, "gatenames", m, CAST);
    let vc = b.shared.vc;
    b.add_mesh("gates", frame, vc, DMat4::IDENTITY, BOTH);
}
