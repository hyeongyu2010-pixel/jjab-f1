//! 차도, 보도, 블록 안쪽, 백사장.

use std::f64::consts::FRAC_PI_2;

use f1_core::city::outer::CHANNEL;
use f1_core::city::plan::{COLS, PROMENADE, ROWS, SHORE, TUNNEL, TUNNEL_HALF, TUNNEL_ROOF};
use f1_core::city::{warp, Block, Zone, CORNER, CURB, ON_GRADE};
use f1_core::jsmath::{cos, hypot, sin};

use super::{Layer, Site, P};
use crate::builder::*;
use crate::types::*;

/// 셰이더가 구분하는 바닥 (`shaders/street.wgsl`).
pub(super) mod kind {
    pub const ROAD: f32 = 0.0;
    pub const PLAIN: f32 = 1.0;
    pub const WALK: f32 = 2.0;
    pub const LOT: f32 = 3.0;
    pub const GRASS: f32 = 4.0;
    pub const PLAZA: f32 = 5.0;
    pub const SAND: f32 = 6.0;
    pub const DECK: f32 = 7.0;
    pub const ONE_WAY: f32 = 8.0;
}

pub(super) fn material(b: &mut Builder) -> MaterialId {
    let (noise, asphalt) = (b.tex_id("noise"), b.tex_id("asphalt"));
    b.mat(Material {
        shader: Shader::Street,
        roughness: 0.9,
        textures: [Some(noise), Some(asphalt), None, None],
        ..Default::default()
    })
}

/// 산책로 잔디밭의 `v` 구간.
pub(super) const LAWN: [f64; 2] = [396.0, 438.0];

struct Ground<'a, 'b> {
    s: &'a Site<'b>,
    layer: Layer,
    /// 넓은 들판.
    field: Layer,
}

/// `a`에서 `b`까지 `step` 이하로 나눈 눈금.
pub(super) fn cuts(a: f64, b: f64, step: f64) -> Vec<f64> {
    let n = ((b - a) / step).ceil().max(1.0) as usize;
    (0..=n).map(|i| a + (b - a) * i as f64 / n as f64).collect()
}

impl Ground<'_, '_> {
    fn point(&self, u: f64, v: f64, up: f64, x: Extra) -> P {
        let [px, pz] = warp(u, v);
        let [h, hx, hz] = f1_core::city::land(px, pz, v);
        let mut y = h + up;
        // 피트 레인 밑의 산책로는 리본 아래로 숨긴다
        if up > 0.0 && v > 366.0 && self.s.inside_track(px, pz) > -0.6 {
            y = h - 0.5;
        }
        let l = 1.0 / (hx * hx + 1.0 + hz * hz).sqrt();
        P {
            p: [px, y, pz],
            n: [-hx * l, l, -hz * l],
            x,
            ..P::default()
        }
    }

    fn patch(&mut self, us: &[f64], vs: &[f64], up: f64, x: impl Fn(f64, f64) -> Extra) {
        self.lay(us, vs, up, x, false);
    }

    fn lay(&mut self, us: &[f64], vs: &[f64], up: f64, x: impl Fn(f64, f64) -> Extra, wild: bool) {
        for v in vs.windows(2) {
            for u in us.windows(2) {
                let q = [[u[0], v[0]], [u[0], v[1]], [u[1], v[1]], [u[1], v[0]]]
                    .map(|[u, v]| self.point(u, v, up, x(u, v)));
                let (cx, cz) = (q[0].p[0], q[0].p[2]);
                let layer = if wild {
                    &mut self.field
                } else {
                    &mut self.layer
                };
                layer.at(cx, cz).quad(q);
            }
        }
    }

    /// 땅에 놓인 길이 지나는 자리인지.
    fn under(&self, x: f64, z: f64, pad: f64) -> bool {
        self.s.race.is_none() && {
            let h = self.s.city.street_level(x, z).h;
            let mut on = self.s.city.strips_at(x, z, pad);
            on.any(|q| q.0 >= 2 && (q.1.h - h).abs() < ON_GRADE)
        }
    }

    /// 들판. 길이 지나는 칸은 잘게 나누고 길 밑을 낮춘다.
    fn field(&mut self, us: &[f64], vs: &[f64]) {
        let grass = |_, _| Extra {
            a: [0.0, 0.0, 0.0, kind::GRASS],
            ..Default::default()
        };
        let circuits = &self.s.city.circuits;
        let depth = |x: f64, z: f64| circuits.iter().fold(-1e9, |m: f64, c| m.max(c.depth(x, z)));
        for v in vs.windows(2) {
            for u in us.windows(2) {
                let (mu, mv) = ((u[0] + u[1]) * 0.5, (v[0] + v[1]) * 0.5);
                let [x, z] = warp(mu, mv);
                if hypot(x, z + 300.0) > super::sky::FIELD + 200.0 {
                    continue;
                }
                let wide = (u[1] - u[0]).max(v[1] - v[0]);
                let deep = depth(x, z);
                if deep > wide {
                    continue;
                }
                let rim = deep > -wide;
                let step = if wide > 60.0 { 20.0 } else { 5.0 };
                let (fu, fv) = (cuts(u[0], u[1], step), cuts(v[0], v[1], step));
                // 길 밑과 서킷 구역 안쪽은 낮춘다
                let low: Vec<Vec<f64>> = fv
                    .iter()
                    .map(|&v| {
                        let at = |&u: &f64| {
                            let [x, z] = warp(u, v);
                            let d = if rim { depth(x, z) } else { -1.0 };
                            if d > 0.0 {
                                0.04 + 0.05 * d
                            } else if self.under(x, z, -0.3) {
                                0.35
                            } else {
                                0.0
                            }
                        };
                        fu.iter().map(at).collect()
                    })
                    .collect();
                if !low.iter().flatten().any(|&q| q > 0.0) {
                    self.lay(u, v, 0.0, grass, true);
                    continue;
                }
                for j in 0..fv.len() - 1 {
                    for i in 0..fu.len() - 1 {
                        let q = [(i, j), (i, j + 1), (i + 1, j + 1), (i + 1, j)];
                        if q.iter().all(|&(i, j)| low[j][i] > 1.2) {
                            continue;
                        }
                        let q =
                            q.map(|(i, j)| self.point(fu[i], fv[j], -low[j][i], grass(0.0, 0.0)));
                        self.field.at(q[0].p[0], q[0].p[2]).quad(q);
                    }
                }
            }
        }
    }

    /// 두 교차로 사이의 차도. `along_u`면 동서 방향.
    fn road(&mut self, along_u: bool, at: f64, half: f64, a: f64, b: f64, ends: [bool; 2]) {
        let up = -self.s.drop();
        let len = b - a;
        let flags = f32::from(u8::from(ends[0])) + 2.0 * f32::from(u8::from(ends[1]));
        let extra = move |d: f64, s: f64| Extra {
            a: [d as f32, (s - a) as f32, half as f32, kind::ROAD],
            b: [len as f32, flags, 0.0, 0.0],
            ..Default::default()
        };
        if along_u {
            // 오른쪽 통행: 동쪽으로 갈 때 +v가 오른쪽
            let x = move |u: f64, v: f64| extra(v - at, u);
            if at == TUNNEL[0][1] {
                let h = TUNNEL_HALF + 0.3;
                let open = [
                    [TUNNEL[0][0], TUNNEL_ROOF[0]],
                    [TUNNEL_ROOF[1], TUNNEL[1][0]],
                ];
                let mut us = vec![a, b];
                for o in open.as_flattened() {
                    if *o > a && *o < b {
                        us.push(*o);
                    }
                }
                us.sort_by(f64::total_cmp);
                for w in us.windows(2) {
                    let m = (w[0] + w[1]) * 0.5;
                    let us = cuts(w[0], w[1], 12.0);
                    if open.iter().any(|o| m > o[0] && m < o[1]) {
                        self.patch(&us, &[at - half, at - h], up, x);
                        self.patch(&us, &[at + h, at + half], up, x);
                    } else {
                        self.patch(&us, &[at - half, at - h, at + h, at + half], up, x);
                    }
                }
                return;
            }
            self.patch(&cuts(a, b, 16.0), &[at - half, at, at + half], up, x);
        } else {
            let x = move |u: f64, v: f64| extra(at - u, v);
            self.patch(&[at - half, at, at + half], &cuts(a, b, 16.0), up, x);
        }
    }

    fn plain(&mut self, r: [f64; 4]) {
        let x = |_, _| Extra {
            a: [0.0, 0.0, 0.0, kind::PLAIN],
            ..Default::default()
        };
        let up = -self.s.drop();
        self.patch(&cuts(r[0], r[2], 18.0), &cuts(r[1], r[3], 18.0), up, x);
    }

    fn block(&mut self, k: &Block) {
        let fine = k.zone == Zone::Waterfront && self.s.race.is_some();
        let step = if fine {
            4.0
        } else if k.zone == Zone::Waterfront {
            6.0
        } else {
            18.0
        };
        // 모서리가 뾰족해지는 안쪽 사각형의 눈금이 바깥 고리의 눈금이다
        let us = cuts(k.u0 + CORNER, k.u1 - CORNER, step);
        let vs = cuts(k.v0 + CORNER, k.v1 - CORNER, step);
        const ARC: usize = 5;
        let ring = |inset: f64| -> Vec<[f64; 2]> {
            let r = CORNER - inset;
            let (u0, u1) = (us[0], us[us.len() - 1]);
            let (v0, v1) = (vs[0], vs[vs.len() - 1]);
            let mut out = Vec::new();
            let arc = |out: &mut Vec<[f64; 2]>, cu: f64, cv: f64, q: usize| {
                out.extend((0..=ARC).map(|i| {
                    let a = (q as f64 + i as f64 / ARC as f64) * FRAC_PI_2;
                    [cu + cos(a) * r, cv + sin(a) * r]
                }));
            };
            let (iu, iv) = (&us[1..us.len() - 1], &vs[1..vs.len() - 1]);
            arc(&mut out, u1, v1, 0);
            out.extend(iu.iter().rev().map(|&u| [u, v1 + r]));
            arc(&mut out, u0, v1, 1);
            out.extend(iv.iter().rev().map(|&v| [u0 - r, v]));
            arc(&mut out, u0, v0, 2);
            out.extend(iu.iter().map(|&u| [u, v0 - r]));
            arc(&mut out, u1, v0, 3);
            out.extend(iv.iter().map(|&v| [u1 + r, v]));
            out
        };
        let inner = match k.zone {
            Zone::Park => kind::GRASS,
            Zone::Plaza | Zone::Waterfront => kind::PLAZA,
            Zone::Flats | Zone::Houses | Zone::Dome => kind::GRASS,
            _ => kind::LOT,
        };
        // (안으로 들어간 거리, 높이, 바깥쪽 재질)
        let drop = -self.s.drop() - 0.02;
        let steps = [
            (0.0, drop, kind::WALK),
            (0.0, CURB, kind::WALK),
            (0.18, CURB, kind::WALK),
            (k.walk.min(CORNER), CURB, kind::WALK),
            (CORNER, CURB, inner),
        ];
        for w in steps.windows(2) {
            let (a, b) = (ring(w[0].0), ring(w[1].0));
            let n = a.len();
            for i in 0..n {
                let j = (i + 1) % n;
                let up = w[0].0 == w[1].0;
                let e = |inset: f64| Extra {
                    a: [inset as f32, u8::from(up).into(), k.walk as f32, w[1].2],
                    ..Default::default()
                };
                let mut q = [
                    self.point(a[i][0], a[i][1], w[0].1, e(w[0].0)),
                    self.point(b[i][0], b[i][1], w[1].1, e(w[1].0)),
                    self.point(b[j][0], b[j][1], w[1].1, e(w[1].0)),
                    self.point(a[j][0], a[j][1], w[0].1, e(w[0].0)),
                ];
                if up {
                    // 연석의 옆면
                    let (dx, dz) = (q[3].p[0] - q[0].p[0], q[3].p[2] - q[0].p[2]);
                    let l = f1_core::jsmath::hypot(dx, dz).max(1e-6);
                    for p in &mut q {
                        p.n = [dz / l, 0.0, -dx / l];
                    }
                }
                let (x, z) = (q[0].p[0], q[0].p[2]);
                self.layer.at(x, z).quad(q);
            }
        }
        let e = |_, _| Extra {
            a: [CORNER as f32, 0.0, k.walk as f32, inner],
            ..Default::default()
        };
        if k.zone == Zone::Waterfront {
            // 산책로 가운데의 잔디밭. 80 m마다 길이 난다
            let lawn = |u: f64, v: f64| {
                let gap = (u / 80.0 - (u / 80.0).round()).abs() * 80.0;
                gap > 6.0 && v > LAWN[0] && v < LAWN[1]
            };
            for v in vs.windows(2) {
                for u in us.windows(2) {
                    let green = lawn((u[0] + u[1]) * 0.5, (v[0] + v[1]) * 0.5);
                    let kind = if green { kind::GRASS } else { inner };
                    let e = |_, _| Extra {
                        a: [CORNER as f32, 0.0, k.walk as f32, kind],
                        ..Default::default()
                    };
                    self.patch(u, v, CURB, e);
                }
            }
        } else {
            self.patch(&us, &vs, CURB, e);
        }
        // 둥근 모서리 바깥의 차도
        let up = -self.s.drop();
        let plain = Extra {
            a: [0.0, 0.0, 0.0, kind::PLAIN],
            ..Default::default()
        };
        for (cu, cv, pu, pv, q) in [
            (k.u1 - CORNER, k.v1 - CORNER, k.u1, k.v1, 0),
            (k.u0 + CORNER, k.v1 - CORNER, k.u0, k.v1, 1),
            (k.u0 + CORNER, k.v0 + CORNER, k.u0, k.v0, 2),
            (k.u1 - CORNER, k.v0 + CORNER, k.u1, k.v0, 3),
        ] {
            let tip = self.point(pu, pv, up, plain);
            let arc: Vec<P> = (0..=ARC)
                .map(|i| {
                    let a = (q as f64 + i as f64 / ARC as f64) * FRAC_PI_2;
                    self.point(cu + cos(a) * CORNER, cv + sin(a) * CORNER, up, plain)
                })
                .collect();
            let mesh = self.layer.at(tip.p[0], tip.p[2]);
            for w in arc.windows(2) {
                let v = [tip, w[0], w[1]].map(|p| mesh.point(p));
                mesh.indices.extend(v);
            }
        }
    }
}

pub(super) fn ground(b: &mut Builder, s: &Site) {
    let mut g = Ground {
        s,
        layer: Layer::default(),
        field: Layer::wide(5),
    };
    let (nc, nr) = (COLS.len(), ROWS.len());
    let cell = |i: i64, j: i64| -> Option<usize> {
        if i < 0 || j < 0 || i as usize >= nc - 1 || j as usize >= nr {
            return None;
        }
        let u = (COLS[i as usize].at + COLS[i as usize + 1].at) * 0.5;
        let v = ROWS
            .get(j as usize + 1)
            .map_or(PROMENADE - 40.0, |l| (ROWS[j as usize].at + l.at) * 0.5);
        s.city.block_at(u, v)
    };
    for j in 0..nr {
        for i in 0..nc {
            let (c, r) = (COLS[i], ROWS[j]);
            let (ii, jj) = (i as i64, j as i64);
            let around = [
                cell(ii - 1, jj - 1),
                cell(ii, jj - 1),
                cell(ii - 1, jj),
                cell(ii, jj),
            ];
            if around[0].is_none() || around.iter().any(|&c| c != around[0]) {
                let r = [c.at - c.half, r.at - r.half, c.at + c.half, r.at + r.half];
                g.plain(r);
            }
            if i + 1 < nc && (cell(ii, jj - 1).is_none() || cell(ii, jj - 1) != cell(ii, jj)) {
                let n = COLS[i + 1];
                // 만나는 길이 있을 때만 횡단보도를 그린다
                let four = |i: i64| {
                    cell(i - 1, jj - 1) != cell(i, jj - 1) || cell(i - 1, jj) != cell(i, jj)
                };
                g.road(
                    true,
                    r.at,
                    r.half,
                    c.at + c.half,
                    n.at - n.half,
                    [four(ii), four(ii + 1)],
                );
            }
            if j + 1 < nr && (cell(ii - 1, jj).is_none() || cell(ii - 1, jj) != cell(ii, jj)) {
                let n = ROWS[j + 1];
                let four = |j: i64| {
                    cell(ii - 1, j - 1) != cell(ii - 1, j) || cell(ii, j - 1) != cell(ii, j)
                };
                g.road(
                    false,
                    c.at,
                    c.half,
                    r.at + r.half,
                    n.at - n.half,
                    [four(jj), four(jj + 1)],
                );
            }
        }
    }
    for k in &s.city.blocks {
        g.block(k);
    }
    // 산책로 양 끝과 백사장
    let last = COLS[nc - 1];
    for (a, b) in [
        (COLS[0].at - COLS[0].half, COLS[0].at + COLS[0].half),
        (last.at - last.half, last.at + last.half),
    ] {
        g.plain([a, ROWS[nr - 1].at + ROWS[nr - 1].half, b, PROMENADE]);
    }
    let sand = |_, _| Extra {
        a: [0.0, 0.0, 0.0, kind::SAND],
        ..Default::default()
    };
    // 수로의 둑은 잘게 나눈다
    let [cu, half, end] = CHANNEL;
    let (c0, c1) = (cu - half - 6.0, cu + half + 6.0);
    let mut us = cuts(-2600.0, c0, 24.0);
    us.extend(&cuts(c0, c1, 3.0)[1..]);
    us.extend(&cuts(c1, 2600.0, 24.0)[1..]);
    g.patch(&us, &cuts(PROMENADE - 0.5, SHORE + 60.0, 6.0), 0.0, sand);
    // 도시 둘레의 들판
    let (u0, u1) = (COLS[0].at - COLS[0].half, last.at + last.half);
    let v0 = ROWS[0].at - ROWS[0].half;
    let mut far = if s.race.is_some() {
        vec![-2800.0]
    } else {
        cuts(-7000.0, -2800.0, 150.0)
    };
    let mut vs = far.clone();
    vs.extend(&cuts(-2800.0, PROMENADE, 40.0)[1..]);
    let sides = if s.race.is_some() {
        vec![-2600.0]
    } else {
        cuts(-6650.0, -2600.0, 150.0)
    };
    let mut west = sides.clone();
    west.extend(&cuts(-2600.0, u0, 40.0)[1..]);
    let mut east = cuts(c1, 2600.0, 40.0);
    east.extend(sides.iter().rev().skip(1).map(|u| -u));
    g.field(&west, &vs);
    g.field(&cuts(u1, c0, 40.0), &vs);
    g.field(&east, &vs);
    let head = vs.partition_point(|&v| v < end - 6.0) - 1;
    g.field(&cuts(c0, c1, 40.0), &vs[..=head]);
    g.field(&cuts(c0, c1, 3.0), &cuts(vs[head], PROMENADE, 4.0));
    far.extend(&cuts(-2800.0, v0, 40.0)[1..]);
    g.field(&cuts(u0, u1, 40.0), &far);

    let m = material(b);
    g.layer.flush(b, "street", m, RECEIVE);
    g.field.flush(b, "field", m, RECEIVE);
}
