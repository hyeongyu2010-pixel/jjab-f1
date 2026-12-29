//! 고가도로와 지하차도.

use f1_core::city::strip::{Strip, StripKind};
use f1_core::city::LOW;

use f1_core::jsmath;
use f1_gen::geom::{merge, Geo};

use super::ground::{kind, material};
use super::{signs, Layer, Site, P};
use crate::builder::*;
use crate::canvas;
use crate::prims::{self, bx};
use crate::types::*;

const CONC: [f32; 3] = [0.40, 0.395, 0.38];
const DARK: [f32; 3] = [0.25, 0.25, 0.245];
const TILE: [f32; 3] = [0.62, 0.64, 0.62];
const JOINT: [f32; 3] = [0.5, 0.52, 0.51];
const BAND: [f32; 3] = [0.03, 0.27, 0.33];
const ROOF: [f32; 3] = [0.34, 0.34, 0.33];
const STEEL: [f32; 3] = [0.62, 0.65, 0.67];
/// 고가 난간의 콘크리트 턱. 그 위는 트인 난간이라 아래가 보인다.
const KERB: f64 = 0.42;

pub(super) fn strips(b: &mut Builder, s: &Site) {
    let mut road = Layer::default();
    let mut body = Layer::default();
    let mut lamps = Layer::default();
    let mut lined = Layer::default();
    let mut boards = Layer::default();
    for t in &s.city.strips {
        surface(&mut road, t, s.drop());
        match t.kind {
            StripKind::Deck => deck(&mut body, t, s),
            StripKind::Cut => cut(&mut body, &mut lined, &mut lamps, t, s),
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
    // 지하차도의 벽과 천장은 등 빛을 받아 스스로 조금 밝다
    let lining = b.mat(Material {
        shader: Shader::Concrete,
        roughness: 0.6,
        textures: [Some(b.tex_id("noise")), None, None, None],
        emissive: [0.15, 0.142, 0.125],
        ..Default::default()
    });
    lined.flush(b, "lining", lining, BOTH);
    let mut frames = Vec::new();
    for t in s.city.strips.iter().take(2) {
        guide_signs(&mut boards, &mut frames, t, s);
    }
    let tex = b.tex(canvas::road_signs());
    let face = b.mapped(tex, 0.55, false);
    boards.flush(b, "roadsigns", face, CAST);
    let metal = b.shared.metal;
    b.instanced("signframes", &frame(), metal, frames, CAST);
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
    let paint = if t.one_way { kind::ONE_WAY } else { kind::DECK };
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
                    a: [-d as f32, t.s[i] as f32, t.half as f32, paint],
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
            let top = if wall { KERB } else { 0.0 };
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
                rails(m, t, k, sg, y0, y1);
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

/// 난간의 가로대 둘과 기둥.
fn rails(m: &mut Mesh, t: &Strip, k: usize, sg: f64, y0: f64, y1: f64) {
    let (a, b) = (t.half + 0.12, t.half + 0.2);
    for [lo, hi] in [[0.66, 0.74], [0.98, 1.08]] {
        for [p, q] in [[[a, lo], [a, hi]], [[a, hi], [b, hi]], [[b, hi], [b, lo]]] {
            let at = |y: f64| [p[0], y + p[1], q[0], y + q[1]];
            side(m, t, k, sg, at(y0), at(y1), STEEL);
        }
    }
    if k % 2 == 0 {
        let c = t.side(k, sg * (t.half + 0.17));
        let r = 0.045;
        for (dx, dz) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
            let at = |s: f64, y: f64| [c[0] + (dx - dz * s) * r, y, c[2] + (dz + dx * s) * r];
            let (lo, hi) = (y0 + KERB, y0 + 1.0);
            m.face(
                [at(1.0, lo), at(-1.0, lo), at(-1.0, hi), at(1.0, hi)],
                STEEL,
            );
        }
    }
}

/// 길 위를 가로지르는 표지판 문형: 폭 1, 뿌리가 원점.
fn frame() -> Geo {
    merge([
        bx(0.012, 7.6, 0.26, -0.5, 3.8, 0.0),
        bx(0.012, 7.6, 0.26, 0.5, 3.8, 0.0),
        bx(1.0, 0.24, 0.3, 0.0, 7.3, 0.0),
        bx(1.0, 0.16, 0.2, 0.0, 5.5, 0.0),
    ])
}

/// 고가도로의 안내 표지와 지하차도 입구의 이름판.
fn guide_signs(l: &mut Layer, frames: &mut Vec<Instance>, t: &Strip, s: &Site) {
    // `row`번 그림을 `i`에서 달려오는 차 쪽으로 `ahead`만큼 내어 단다
    let mut put = |i: usize, back: bool, d: [f64; 2], y: [f64; 2], row: f64, ahead: f64| {
        let sg = if back { -1.0 } else { 1.0 };
        let at = |d: f64| {
            let p = t.side(i, d * sg);
            [p[0] - t.t[i][0] * ahead * sg, p[2] - t.t[i][1] * ahead * sg]
        };
        let v = 1.0 - row * 0.25;
        let q = signs::Board {
            a: at(d[0]),
            b: at(d[1]),
            y0: y[0],
            y1: y[1],
            uv: [0.0, v - 0.25, 1.0, v],
        };
        signs::board(l.at(q.a[0], q.a[1]), &q, 0.1);
    };
    let index = |s: f64| t.s.partition_point(|&q| q < s).min(t.len() - 1);
    let len = t.s[t.len() - 1];
    match t.kind {
        StripKind::Deck => {
            for (at, back, row) in [
                (34.0, false, 0.0),
                (len * 0.62, false, 3.0),
                (len - 34.0, true, 1.0),
            ] {
                let i = index(at);
                let (c, y) = (t.p[i], t.p[i][1]);
                put(i, back, [-0.4, -8.4], [y + 5.4, y + 7.4], row, 0.16);
                let turn = jsmath::atan2(t.t[i][0], t.t[i][1]);
                frames.push(Instance::new(prims::trs(
                    glam::DVec3::new(c[0], y, c[2]),
                    prims::yaw(turn),
                    glam::DVec3::new(2.0 * t.half + 0.8, 1.0, 1.0),
                )));
            }
        }
        StripKind::Cut => {
            for k in (0..t.len() - 1).filter(|&k| t.roof[k] != t.roof[k + 1]) {
                let back = t.roof[k];
                let i = if back { k } else { k + 1 };
                let y = s.street_y(t.p[i][0], t.p[i][2])[0];
                put(i, back, [3.2, -3.2], [y - 0.62, y + 0.98], 2.0, 0.02);
            }
        }
        StripKind::Rural => {}
    }
}

fn cut(l: &mut Layer, lined: &mut Layer, lamps: &mut Layer, t: &Strip, s: &Site) {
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
                // 타일 벽과 띠, 위쪽 콘크리트, 천장
                let m = lined.at(x, z);
                let tile = if k % 3 == 0 { JOINT } else { TILE };
                for (lo, hi, c) in [
                    (-0.1, 0.9, DARK),
                    (0.9, 2.1, tile),
                    (2.1, 2.4, BAND),
                    (2.4, 3.4, tile),
                ] {
                    side(
                        m,
                        t,
                        k,
                        sg,
                        [h, y0 + lo, h, y0 + hi],
                        [h, y1 + lo, h, y1 + hi],
                        c,
                    );
                }
                side(
                    m,
                    t,
                    k,
                    sg,
                    [h, y0 + 3.4, h, c0],
                    [h, y1 + 3.4, h, c1],
                    CONC,
                );
                side(m, t, k, sg, [h, c0, 0.0, c0], [h, c1, 0.0, c1], ROOF);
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
