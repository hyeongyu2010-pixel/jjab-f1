//! 견인줄 (`rope.js`): 고리를 쏘아 다른 차에 걸고, 장력을 두 차에 실제 힘으로
//! 전달한다.
//!
//! [`Rope`]는 차를 들고 있지 않다. `v`(견인하는 차)와 `c`(걸린 차)를 호출할
//! 때마다 넘긴다.

use crate::jsmath::{atan2, clamp, hypot, hypot3, max, min, or};
use crate::physics::{Car, DriverKind, RopeLink};

/// `ROPE`
pub mod consts {
    pub const RANGE: f64 = 48.0;
    pub const MAX: f64 = 80.0;
    pub const FLY: f64 = 90.0;
    pub const K: f64 = 95e3;
    pub const C: f64 = 7.5e3;
    pub const SLIP: f64 = 175e3;
    pub const PULL: f64 = 150e3;
    pub const REEL: f64 = 8.0;
    pub const MIN: f64 = 2.4;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RopeState {
    Fly,
    On,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RopeEvent {
    Hit,
    Miss,
    Slip,
}

/// [`Rope::tick`]의 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RopeTick {
    pub event: Option<RopeEvent>,
    /// 걸린 차가 AI라서 `driver.stuck`, `driver.rev`를 0으로 해야 한다.
    pub reset_ai: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rope {
    /// 로프 번호 ([`RopeLink::rope`]).
    pub id: usize,
    /// 견인하는 차의 `id`.
    pub v: usize,
    /// 걸린 차의 `id`.
    pub c: usize,
    pub k: RopeState,
    pub t: f64,
    /// 장력 (N, 원본 `T`).
    pub tension: f64,
    /// 줄 길이 (`L`).
    pub len: f64,
    /// 두 끝 사이 거리 (`D`).
    pub dist: f64,
    /// 감기(+) / 풀기(-).
    pub reel: f64,
    pub give: bool,
    pub res: f64,
    pub a: [f64; 3],
    pub b: [f64; 3],
    /// 견인차의 앞(0) / 뒤(1) 고리.
    pub va: usize,
    /// 걸린 차의 앞(0) / 뒤(1).
    pub cb: usize,
    /// 날아가는 고리의 위치.
    pub h: [f64; 3],
    pub spd: f64,
    pub far: bool,
}

/// 차체 좌표 (지면 기준 높이 `y`, 뒤쪽 `z`)의 월드 위치.
fn body_point(c: &Car, y: f64, z: f64) -> [f64; 3] {
    let r = c.r;
    let h = y - c.hcg();
    [
        c.p[0] + r[1] * h + r[2] * z,
        c.p[1] + r[4] * h + r[5] * z,
        c.p[2] + r[7] * h + r[8] * z,
    ]
}

/// `o`가 `c`의 앞쪽에 있는지.
fn ahead(c: &Car, o: &Car) -> bool {
    let r = c.r;
    (o.p[0] - c.p[0]) * r[2] + (o.p[1] - c.p[1]) * r[5] + (o.p[2] - c.p[2]) * r[8] < 0.0
}

impl Rope {
    pub fn new(id: usize, v: &Car, c: &Car) -> Rope {
        let mut rope = Rope {
            id,
            v: v.id,
            c: c.id,
            k: RopeState::Fly,
            t: 0.0,
            tension: 0.0,
            len: 0.0,
            dist: 0.0,
            reel: 0.0,
            give: false,
            res: 0.0,
            a: [0.0; 3],
            b: [0.0; 3],
            va: if ahead(v, c) { 0 } else { 1 },
            cb: if ahead(c, v) { 0 } else { 1 },
            h: [0.0; 3],
            spd: v.speed,
            far: false,
        };
        rope.h = rope.point_a(v);
        rope
    }

    /// 견인차 쪽 끝 (`A()`).
    pub fn point_a(&mut self, v: &Car) -> [f64; 3] {
        // 고리가 없는 차는 원본에서 오류다. 차 중심 높이를 쓴다.
        let hook = v.d.hook.unwrap_or([[v.hcg(), 0.0]; 2]);
        self.a = body_point(v, hook[self.va][0], hook[self.va][1]);
        self.a
    }

    /// 걸린 차 쪽 끝 (`B()`).
    pub fn point_b(&mut self, c: &Car) -> [f64; 3] {
        let z = if self.cb != 0 { 1.0 } else { -1.0 } * (c.d.hl - 0.22);
        self.b = body_point(c, max(0.32, c.d.hr + 0.22), z);
        self.b
    }

    fn span(a: [f64; 3], b: [f64; 3]) -> f64 {
        hypot3(b[0] - a[0], b[1] - a[1], b[2] - a[2])
    }

    /// 고리가 걸렸다. `len`이 없으면 지금 거리보다 조금 길게.
    pub fn attach(&mut self, v: &mut Car, c: &mut Car, len: Option<f64>) {
        let a = self.point_a(v);
        let b = self.point_b(c);
        self.k = RopeState::On;
        self.t = 0.0;
        self.dist = Self::span(a, b);
        self.len = len.unwrap_or(self.dist + 0.3);
        c.rope = Some(RopeLink {
            rope: self.id,
            other: v.id,
        });
        v.hook_r = Some(RopeLink {
            rope: self.id,
            other: c.id,
        });
        c.asleep = false;
        v.asleep = false;
    }

    pub fn free(&mut self, v: &mut Car, c: &mut Car) {
        if c.rope.is_some_and(|l| l.rope == self.id) {
            c.rope = None;
        }
        if v.hook_r.is_some_and(|l| l.rope == self.id) {
            v.hook_r = None;
        }
        self.k = RopeState::Off;
    }

    /// 게임 틱마다. `own_c`는 `W.own(c)` (플레이어의 차인지).
    pub fn tick(&mut self, h: f64, v: &mut Car, c: &mut Car, own_c: bool) -> RopeTick {
        let mut out = RopeTick::default();
        self.t += h;
        if self.k == RopeState::Fly {
            let b = self.point_b(c);
            let dx = b[0] - self.h[0];
            let dy = b[1] - self.h[1];
            let dz = b[2] - self.h[2];
            let d = hypot3(dx, dy, dz);
            let s = (consts::FLY + max(self.spd, c.speed)) * h;
            if d <= s + 0.3 {
                self.attach(v, c, None);
                out.event = Some(RopeEvent::Hit);
                return out;
            }
            self.h[0] += dx / d * s;
            self.h[1] += dy / d * s;
            self.h[2] += dz / d * s;
            let a = self.point_a(v);
            self.dist = Self::span(a, self.h);
            self.len = self.dist * 1.02 + 0.2;
            if self.t > 1.3 || self.dist > consts::RANGE * 1.5 {
                out.event = Some(RopeEvent::Miss);
            }
            return out;
        }
        // 목표가 트럭의 앞뒤로 넘어가면 줄이 나오는 쪽도 바뀐다
        if !self.far {
            let r = v.r;
            let z = (c.p[0] - v.p[0]) * r[2] + (c.p[2] - v.p[2]) * r[8];
            let w = if self.va != 0 {
                if z < -3.2 {
                    0
                } else {
                    1
                }
            } else if z > 3.2 {
                1
            } else {
                0
            };
            if w != self.va {
                let d0 = self.dist;
                self.va = w;
                let a = self.point_a(v);
                let b = self.point_b(c);
                let d1 = Self::span(a, b);
                self.len += d1 - d0;
                self.dist = d1;
            }
        }
        // 늘어진 줄은 저절로 감긴다
        if !self.far {
            if self.reel < 0.0 {
                self.len = min(consts::MAX, self.len + 11.0 * h);
            } else if self.dist < self.len - 1.5 && self.len > 5.0 {
                self.len = max(max(5.0, self.dist + 0.6), self.len - 5.0 * h);
            }
        }
        // 운전자가 없는 차만 힘없이 끌려온다
        if c.driver == DriverKind::None && !own_c && !c.far {
            self.give = true;
        } else if c.driver == DriverKind::Ai {
            self.give = false; // AI 차는 끝까지 버틴다
            out.reset_ai = true;
        }
        if self.dist > consts::MAX + 8.0 && !self.far {
            out.event = Some(RopeEvent::Slip);
        }
        out
    }

    /// 힘을 뺀 차: 중립에 두고 앞바퀴는 끌리는 쪽으로.
    pub fn coast(&mut self, h: f64, v: &Car, c: &mut Car) {
        let r = c.r;
        let a = self.point_a(v);
        let dx = a[0] - c.p[0];
        let dz = a[2] - c.p[2];
        let x = dx * r[0] + dz * r[6];
        let z = dx * r[2] + dz * r[8];
        c.thr = 0.0;
        c.brk = 0.0;
        c.boost = false;
        let t = if self.cb != 0 {
            0.0
        } else {
            clamp(atan2(x, -z) / (c.spec.lock * 0.01745), -1.0, 1.0)
        };
        c.steer += clamp(t - c.steer, -h * 4.0, h * 4.0);
        if c.gear < 1 {
            c.gear = 1;
        }
        if self.cb != 0 && c.v_f < 0.0 {
            c.w[1] *= 1.0 - min(0.5, h * 2.5);
        }
    }

    /// 물리 스텝마다: 늘어난 줄의 탄성과 감쇠 → 장력.
    pub fn step(&mut self, dt: f64, v: &mut Car, c: &mut Car) {
        if self.k != RopeState::On {
            return;
        }
        let a = self.point_a(v);
        let b = self.point_b(c);
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let dz = b[2] - a[2];
        self.dist = or(hypot3(dx, dy, dz), 1e-6);
        let d = self.dist;
        let mut n = [dx / d, dy / d, dz / d];
        let soft = v.far || c.far;
        let u = c.fsd == 1 || v.fsd == 1;
        let k = if soft {
            if u {
                6e4
            } else {
                26e3
            }
        } else {
            consts::K
        };
        let damp = if soft { 7e3 } else { consts::C };
        let slip = if u {
            8e5
        } else if soft {
            95e3
        } else {
            consts::SLIP
        };
        if v.towed || c.towed || v.kin || c.kin {
            self.tension = 0.0;
            return;
        }
        if self.reel > 0.0 && !self.far {
            self.len = max(
                consts::MIN,
                self.len - consts::REEL * dt * clamp(1.05 - self.tension / consts::PULL, 0.0, 1.0),
            );
        }
        let e = d - self.len;
        if e <= 0.0 {
            self.tension = 0.0;
            return;
        }
        let mut t = max(
            0.0,
            k * e
                + damp
                    * ((c.v[0] - v.v[0]) * n[0]
                        + (c.v[1] - v.v[1]) * n[1]
                        + (c.v[2] - v.v[2]) * n[2]),
        );
        if t > slip {
            if self.len < consts::MAX && !self.far {
                self.len = min(consts::MAX, self.len + max(0.0, e - slip / k) * 0.5);
            }
            t = slip;
        }
        self.tension = t;
        pull(v, a, n, t, dt);
        n = [-n[0], -n[1], -n[2]];
        pull(c, b, n, t, dt);
    }
}

/// 한 점에 힘을 준다. 위아래 지레 길이는 줄여서 줄 때문에 쉽게 뒤집히지 않게 한다.
fn pull(c: &mut Car, at: [f64; 3], n: [f64; 3], t: f64, dt: f64) {
    // fsd1은 줄에 걸려도 아무 영향을 받지 않는다
    if c.far || c.hold || c.air != 0 || c.fsd == 1 {
        return;
    }
    let r = c.r;
    let x = at[0] - c.p[0];
    let y = (at[1] - c.p[1]) * 0.3;
    let z = at[2] - c.p[2];
    let fx = n[0] * t;
    let fy = n[1] * t * 0.5;
    let fz = n[2] * t;
    let j = dt / c.m;
    c.v[0] += fx * j;
    c.v[1] += fy * j;
    c.v[2] += fz * j;
    let tx = y * fz - z * fy;
    let ty = z * fx - x * fz;
    let tz = x * fy - y * fx;
    c.w[0] += (tx * r[0] + ty * r[3] + tz * r[6]) / c.iz * dt * 0.6;
    c.w[1] += (tx * r[1] + ty * r[4] + tz * r[7]) / c.iy * dt;
    c.w[2] += (tx * r[2] + ty * r[5] + tz * r[8]) / c.ix * dt * 0.6;
    c.asleep = false;
}

/// 겨냥: 가까우면서 진행 방향(또는 바로 뒤)에 있는 차의 `id`.
pub fn aim<'a>(cars: impl IntoIterator<Item = &'a Car>, v: &Car) -> Option<usize> {
    let mut best = None;
    let mut score = 1e9;
    let r = v.r;
    for c in cars {
        if c.id == v.id
            || c.towed
            || c.kin
            || c.air != 0
            || c.ghost
            || c.rope.is_some()
            || c.hook_r.is_some_and(|l| l.other == v.id)
        {
            continue;
        }
        let dx = c.p[0] - v.p[0];
        let dz = c.p[2] - v.p[2];
        let d = hypot(dx, dz);
        if d > consts::RANGE || (c.p[1] - v.p[1]).abs() > 5.0 {
            continue;
        }
        let z = (dx * r[2] + dz * r[8]) / or(d, 1.0);
        let s = d + if z < 0.0 {
            (1.0 + z) * 26.0
        } else {
            14.0 + (1.0 - z) * 26.0
        };
        if s < score {
            score = s;
            best = Some(c.id);
        }
    }
    best
}
