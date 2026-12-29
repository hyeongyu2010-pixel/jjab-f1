//! 고가도로와 지하차도.

use f1_core::city::strip::{Strip, StripKind};
use f1_core::city::LOW;

use super::ground::{kind, material};
use super::{Layer, Site, P};
use crate::builder::*;
use crate::prims::{self, bx};
use crate::types::*;

const CONC: [f32; 3] = [0.40, 0.395, 0.38];
const DARK: [f32; 3] = [0.25, 0.25, 0.245];
const TILE: [f32; 3] = [0.62, 0.64, 0.62];

pub(super) fn strips(b: &mut Builder, s: &Site) {
    let mut road = Layer::default();
    let mut body = Layer::default();
    let mut lamps = Layer::default();
    for t in &s.city.strips {
        surface(&mut road, t, s.drop());
        match t.kind {
            StripKind::Deck => deck(&mut body, t, s),
            StripKind::Cut => cut(&mut body, &mut lamps, t, s),
            StripKind::Rural => {}
        }
    }
    let m = material(b);
    if s.race.is_none() {
        b.materials[m.0].depth_bias = 2;
    }
    road.flush(b, "deck", m, RECEIVE);
    let conc = b.mat(Material {
        shader: Shader::Concrete,
        roughness: 0.88,
        textures: [Some(b.tex_id("noise")), None, None, None],
        ..Default::default()
    });
    body.flush(b, "structure", conc, BOTH);
    let lit = b.mat(Material {
        emissive: hex("#ffe2b0").map(|c| c * 5.0),
        ..Default::default()
    });
    lamps.flush(b, "tunnellamps", lit, NONE);

    // 기둥과 가로보
    let mut post = bx(2.0, 1.0, 1.5, 0.0, 0.5, 0.0);
    let n = post.count();
    post.set("color", 3, CONC.repeat(n));
    let mut beam = bx(15.0, 1.5, 1.9, 0.0, -0.75, 0.0);
    let n = beam.count();
    beam.set("color", 3, CONC.repeat(n));
    let (mut posts, mut beams) = (Vec::new(), Vec::new());
    for [x, y, z, a] in s.city.pillars() {
        let g = s.street_y(x, z)[0];
        let top = y - 1.25;
        let r = prims::yaw(a);
        posts.push(Instance::new(prims::trs(
            glam::DVec3::new(x, g - 0.4, z),
            r,
            glam::DVec3::new(1.0, top - g + 0.3, 1.0),
        )));
        beams.push(Instance::new(prims::trs(
            glam::DVec3::new(x, top, z),
            r,
            glam::DVec3::ONE,
        )));
    }
    b.instanced("pillars", &post, conc, posts, BOTH);
    b.instanced("beams", &beam, conc, beams, BOTH);
}

fn surface(l: &mut Layer, t: &Strip, drop: f64) {
    for k in 0..t.len() - 1 {
        let at = |i: usize, d: f64| {
            let p = t.side(i, d);
            let q = (t.slope[i] * t.slope[i] + 1.0).sqrt();
            P {
                p: [p[0], p[1] + 0.012 - drop, p[2]],
                n: [
                    -t.slope[i] * t.t[i][0] / q,
                    1.0 / q,
                    -t.slope[i] * t.t[i][1] / q,
                ],
                x: Extra {
                    a: [-d as f32, t.s[i] as f32, t.half as f32, kind::DECK],
                    ..Default::default()
                },
                ..P::default()
            }
        };
        let p = t.p[k];
        let m = l.at(p[0], p[2]);
        for w in [[t.half, 0.0], [0.0, -t.half]] {
            m.quad([at(k, w[0]), at(k, w[1]), at(k + 1, w[1]), at(k + 1, w[0])]);
        }
    }
}

/// 길을 따라 이어지는 옆면: 단면의 두 점 `(옆, 높이)`를 조각 `k`에서 잇는다.
fn side(m: &mut Mesh, t: &Strip, k: usize, sg: f64, a: [f64; 4], b: [f64; 4], c: [f32; 3]) {
    // a = [d0, y0, d1, y1] 앞, b = 뒤 (높이는 절대값)
    let p = |i: usize, d: f64, y: f64| {
        let q = t.side(i, sg * d);
        [q[0], y, q[2]]
    };
    let q = [
        p(k, a[0], a[1]),
        p(k, a[2], a[3]),
        p(k + 1, b[2], b[3]),
        p(k + 1, b[0], b[1]),
    ];
    if sg < 0.0 {
        m.face(q, c);
    } else {
        m.face([q[0], q[3], q[2], q[1]], c);
    }
}

fn deck(l: &mut Layer, t: &Strip, s: &Site) {
    let h = t.half;
    let ground: Vec<f64> = t.p.iter().map(|p| s.street_y(p[0], p[2])[0]).collect();
    let low = |i: usize| t.p[i][1] - ground[i] < LOW;
    // 옆면의 아래 끝
    let foot = |i: usize, closed: bool| {
        if closed {
            ground[i] - 0.4
        } else {
            t.p[i][1] - 1.25
        }
    };
    for k in 0..t.len() - 1 {
        let closed = low(k);
        let (y0, y1) = (t.p[k][1], t.p[k + 1][1]);
        let m = l.at(t.p[k][0], t.p[k][2]);
        for (e, sg) in [1.0, -1.0].into_iter().enumerate() {
            let (f0, f1) = (foot(k, closed), foot(k + 1, closed));
            let wall = t.wall[e][k] && t.wall[e][k + 1];
            let top = if wall { 1.0 } else { 0.0 };
            let o = h + 0.32;
            if wall {
                side(
                    m,
                    t,
                    k,
                    sg,
                    [h, y0, h, y0 + top],
                    [h, y1, h, y1 + top],
                    CONC,
                );
                side(
                    m,
                    t,
                    k,
                    sg,
                    [h, y0 + top, o, y0 + top],
                    [h, y1 + top, o, y1 + top],
                    CONC,
                );
            }
            side(
                m,
                t,
                k,
                sg,
                [o, y0 + top, o, f0],
                [o, y1 + top, o, f1],
                CONC,
            );
            if !closed {
                side(m, t, k, sg, [o, f0, 0.0, f0], [o, f1, 0.0, f1], DARK);
            }
        }
        if closed != low(k + 1) {
            let i = k + 1;
            let y = t.p[i][1] - 1.2;
            let (a, b) = (t.side(i, h + 0.3), t.side(i, -h - 0.3));
            let g = ground[i] - 0.3;
            let q = [
                [a[0], g, a[2]],
                [b[0], g, b[2]],
                [b[0], y, b[2]],
                [a[0], y, a[2]],
            ];
            let q = if !closed { q } else { [q[1], q[0], q[3], q[2]] };
            m.face(q, CONC);
        }
    }
}

fn cut(l: &mut Layer, lamps: &mut Layer, t: &Strip, s: &Site) {
    let h = t.half;
    let ground: Vec<f64> = t.p.iter().map(|p| s.street_y(p[0], p[2])[0]).collect();
    for k in 0..t.len() - 1 {
        let roof = t.roof[k] && t.roof[k + 1];
        let (y0, y1) = (t.p[k][1], t.p[k + 1][1]);
        let (g0, g1) = (ground[k], ground[k + 1]);
        let (x, z) = (t.p[k][0], t.p[k][2]);
        let m = l.at(x, z);
        for (e, sg) in [1.0, -1.0].into_iter().enumerate() {
            let wall = t.wall[e][k] && t.wall[e][k + 1];
            let o = h + 0.75;
            if roof {
                let (c0, c1) = (g0 - 0.7, g1 - 0.7);
                // 타일 벽, 위쪽 콘크리트, 천장
                side(
                    m,
                    t,
                    k,
                    sg,
                    [h, y0 - 0.1, h, y0 + 0.9],
                    [h, y1 - 0.1, h, y1 + 0.9],
                    DARK,
                );
                side(
                    m,
                    t,
                    k,
                    sg,
                    [h, y0 + 0.9, h, y0 + 3.4],
                    [h, y1 + 0.9, h, y1 + 3.4],
                    TILE,
                );
                side(
                    m,
                    t,
                    k,
                    sg,
                    [h, y0 + 3.4, h, c0],
                    [h, y1 + 3.4, h, c1],
                    CONC,
                );
                side(m, t, k, sg, [h, c0, 0.0, c0], [h, c1, 0.0, c1], DARK);
                if k % 2 == 0 {
                    let q = |i: usize, d: f64, y: f64| {
                        let p = t.side(i, sg * d);
                        [p[0], y, p[2]]
                    };
                    let mut q = [
                        q(k, h * 0.62, c0 - 0.03),
                        q(k, h * 0.62 - 0.35, c0 - 0.03),
                        q(k + 1, h * 0.62 - 0.35, c1 - 0.03),
                        q(k + 1, h * 0.62, c1 - 0.03),
                    ];
                    if sg > 0.0 {
                        q.swap(1, 3);
                    }
                    lamps.at(x, z).face(q, [1.0; 3]);
                }
            } else {
                let top = if wall { 1.0 } else { 0.03 };
                side(
                    m,
                    t,
                    k,
                    sg,
                    [h, y0 - 0.1, h, g0 + top],
                    [h, y1 - 0.1, h, g1 + top],
                    CONC,
                );
                side(
                    m,
                    t,
                    k,
                    sg,
                    [h, g0 + top, o, g0 + top],
                    [h, g1 + top, o, g1 + top],
                    CONC,
                );
                side(
                    m,
                    t,
                    k,
                    sg,
                    [o, g0 + top, o, g0 - 0.3],
                    [o, g1 + top, o, g1 - 0.3],
                    CONC,
                );
            }
        }
        // 입구 위의 난간벽
        if t.roof[k] != t.roof[k + 1] {
            let (i, into) = if t.roof[k] { (k, -1.0) } else { (k + 1, 1.0) };
            let g = ground[i];
            let at = |d: f64, y: f64, f: f64| {
                let p = t.side(i, d);
                [p[0] + t.t[i][0] * f, y, p[2] + t.t[i][1] * f]
            };
            let o = h + 0.75;
            for (f, y0, y1, turn) in [
                (0.0, g - 0.75, g + 1.0, false),
                (into * 0.4, g - 0.3, g + 1.0, true),
            ] {
                let mut q = [at(o, y0, f), at(-o, y0, f), at(-o, y1, f), at(o, y1, f)];
                if (into < 0.0) != turn {
                    q.swap(0, 1);
                    q.swap(2, 3);
                }
                m.face(q, CONC);
            }
            let mut q = [
                at(o, g + 1.0, 0.0),
                at(-o, g + 1.0, 0.0),
                at(-o, g + 1.0, into * 0.4),
                at(o, g + 1.0, into * 0.4),
            ];
            if into < 0.0 {
                q.swap(1, 3);
            }
            m.face(q, CONC);
        }
    }
}
