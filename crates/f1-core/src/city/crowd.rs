//! 보행자: 보도를 따라 걷고, 신호를 기다려 건너고, 차를 피한다.
//!
//! 걷는 길은 격자 좌표로 다룬다. 블록 둘레를 연석에서 `inset`만큼 안쪽으로 돌고,
//! 모퉁이 가까이의 횡단보도에서 맞은편 블록으로 건너간다.

use std::sync::Arc;

use super::plan::{Zone, COLS, ROWS};
use super::roads::{Light, Node, Roads};
use super::{unwarp, warp, City, Spot};
use crate::jsmath::{atan2, cos, hypot, sin};

/// 횡단보도의 가운데 줄이 모퉁이에서 떨어진 거리.
const ZEBRA: f64 = 4.2;
/// 사람의 반지름.
const R: f64 = 0.28;

/// 사람이 피하거나 부딪히는 것.
#[derive(Debug, Clone, Copy)]
pub struct Threat {
    pub car: usize,
    pub p: [f64; 3],
    pub v: [f64; 2],
    /// 앞을 보는 방향.
    pub f: [f64; 2],
    pub hl: f64,
    pub hw: f64,
    /// 신호를 지키는 시내 차량. 사람이 겁내지 않는다.
    pub calm: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mood {
    Walk,
    /// 서서 전화기를 본다. 남은 시간.
    Stand(f64),
    /// 신호를 기다린다.
    Wait,
    /// 옆으로 뛰어 비킨다. 남은 시간.
    Dash(f64),
    /// 달아난다. 남은 시간.
    Flee(f64),
    /// 넘어져 있다. 지난 시간.
    Down(f64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Plan {
    /// 블록 둘레의 `side`번 변을 따라간다. `fwd`는 시계 방향인지.
    Side { b: usize, side: usize, fwd: bool },
    /// 맞은편 `to`로 건넌다.
    Cross {
        from: [f64; 2],
        to: [f64; 2],
        node: Node,
        /// 막아야 하는 차들의 축.
        axis: usize,
        go: bool,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct Person {
    pub p: [f64; 3],
    /// 앞을 보는 방향 `(x, z)`.
    pub f: [f64; 2],
    pub mood: Mood,
    /// 지금 빠르기 (m/s).
    pub speed: f64,
    /// 걸음으로 간 거리.
    pub gait: f64,
    /// 생김새.
    pub look: u32,
    /// 차도에 있는지.
    pub road: bool,
    pub on: bool,
    v: [f64; 3],
    plan: Plan,
    inset: f64,
    pace: f64,
    /// 이 변에서 건널지 정한 자리. 0이면 아직.
    chosen: f64,
    /// 막혀서 서 있는 시간.
    stuck: f64,
}

#[derive(Debug, Clone)]
pub struct Crowd {
    roads: Arc<Roads>,
    pub people: Vec<Person>,
    /// 블록을 고르는 무게의 누적.
    weights: Vec<f64>,
    /// 이번에 차에 치인 `(사람, 차)`.
    pub struck: Vec<(usize, usize)>,
}

/// 변의 바깥 방향 `(du, dv)`. 0부터 북, 동, 남, 서.
const OUT: [[f64; 2]; 4] = [[0.0, -1.0], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]];

/// 사람들을 모으는 거리.
const CLOSE: f64 = 80.0;

impl Person {
    /// 제자리에 서 있는 사람.
    pub fn standing(p: [f64; 3], f: [f64; 2], look: u32) -> Person {
        Person {
            p,
            f,
            mood: Mood::Walk,
            speed: 0.0,
            gait: 0.0,
            look,
            road: false,
            on: true,
            v: [0.0; 3],
            plan: Plan::Side {
                b: 0,
                side: 0,
                fwd: true,
            },
            inset: 2.0,
            pace: 1.3,
            chosen: 0.0,
            stuck: 0.0,
        }
    }
}

impl Crowd {
    pub fn new(c: &City, roads: Arc<Roads>, count: usize) -> Crowd {
        let mut sum = 0.0;
        let weights = c
            .blocks
            .iter()
            .map(|b| {
                let k = match b.zone {
                    Zone::Tower => 3.0,
                    Zone::Shops | Zone::Plaza => 2.6,
                    Zone::Waterfront => 2.6,
                    Zone::Park => 1.5,
                    Zone::Dome | Zone::Flats => 0.9,
                    Zone::Houses => 0.45,
                    Zone::Harbour => 0.12,
                };
                sum += k * (b.u1 - b.u0 + b.v1 - b.v0);
                sum
            })
            .collect();
        let idle = Person {
            on: false,
            ..Person::standing([0.0, -500.0, 0.0], [0.0, 1.0], 0)
        };
        Crowd {
            roads,
            people: vec![idle; count],
            weights,
            struck: Vec::new(),
        }
    }

    /// `k`번 사람을 새 자리에 놓는다. `ok`가 거절하면 거짓.
    pub fn place(
        &mut self,
        c: &City,
        k: usize,
        near: &[[f64; 3]],
        reach: f64,
        rnd: &mut dyn FnMut() -> f64,
        ok: &dyn Fn([f64; 3]) -> bool,
    ) -> bool {
        // 플레이어 둘레의 변에서 고른다
        let close = |b: &super::Block| {
            near.iter().any(|e| {
                let [u, v] = unwarp(e[0], e[2]);
                (b.u0 - u).max(u - b.u1).max(b.v0 - v).max(v - b.v1) < reach
            })
        };
        let mut total = 0.0;
        let mut pick = Vec::new();
        for (i, b) in c.blocks.iter().enumerate() {
            if close(b) {
                total += self.weights[i] - if i > 0 { self.weights[i - 1] } else { 0.0 };
                pick.push((i, total));
            }
        }
        for _ in 0..40 {
            let at = rnd() * total;
            let Some(&(b, _)) = pick.iter().find(|p| p.1 >= at) else {
                return false;
            };
            let block = &c.blocks[b];
            let (lu, lv) = (block.u1 - block.u0, block.v1 - block.v0);
            let along = rnd() * 2.0 * (lu + lv);
            let (side, s) = if along < lu {
                (0, along)
            } else if along < lu + lv {
                (1, along - lu)
            } else if along < 2.0 * lu + lv {
                (2, along - lu - lv)
            } else {
                (3, along - 2.0 * lu - lv)
            };
            // 모퉁이의 횡단보도 둘레가 붐빈다
            let s = if rnd() < 0.35 {
                let l = if side % 2 == 0 { lu } else { lv };
                let k = rnd() * l.min(16.0);
                if rnd() < 0.5 {
                    k
                } else {
                    l - k
                }
            } else {
                s
            };
            // 넓은 보도일수록 흩어져 걷는다
            let inset = 1.5 + rnd() * (block.walk - 2.6).clamp(0.4, 9.0);
            let [u, v] = match side {
                0 => [block.u0 + s, block.v0 + inset],
                1 => [block.u1 - inset, block.v0 + s],
                2 => [block.u0 + s, block.v1 - inset],
                _ => [block.u0 + inset, block.v0 + s],
            };
            let [x, z] = warp(u, v);
            let g = c.street_level(x, z);
            let p = [x, g.h, z];
            // 플레이어 가까이에 모은다
            let far = near.iter().all(|e| hypot(e[0] - x, e[2] - z) > CLOSE);
            if far && rnd() > 0.12 {
                continue;
            }
            let clear = c
                .posts_at(x, z)
                .all(|q| hypot(q.p[0] - x, q.p[1] - z) > q.r + 0.6)
                && c.strips_at(x, z, 0.5).next().is_none();
            if !matches!(g.spot, Spot::Block(_)) || !clear || !ok(p) {
                continue;
            }
            let fwd = rnd() < 0.5;
            let look = (rnd() * 4_294_967_295.0) as u32;
            let stand = rnd() < 0.16;
            let q = &mut self.people[k];
            q.p = p;
            q.look = look;
            q.plan = Plan::Side { b, side, fwd };
            q.inset = inset;
            q.pace = 1.0 + rnd() * 0.75;
            q.mood = if stand {
                Mood::Stand(15.0 + rnd() * 60.0)
            } else {
                Mood::Walk
            };
            let a = rnd() * std::f64::consts::TAU;
            q.f = [cos(a), sin(a)];
            q.v = [0.0; 3];
            q.speed = 0.0;
            q.gait = rnd() * 3.0;
            q.chosen = 0.0;
            q.stuck = 0.0;
            q.road = false;
            q.on = true;
            return true;
        }
        false
    }

    /// `side`번 변의 끝 모퉁이에서 바깥으로 건너는 길. 신호가 없거나 막혔으면 없다.
    fn crossing(&self, c: &City, b: usize, side: usize, at: [f64; 2]) -> Option<Plan> {
        let k = &c.blocks[b];
        let d = OUT[side];
        let line = |lines: &[super::plan::Line], edge: f64, sg: f64| {
            lines
                .iter()
                .position(|l| (l.at - sg * l.half - edge).abs() < 0.6)
        };
        // 건너는 거리와 가까운 모퉁이의 가로지르는 거리
        let (i, j, half) = if side % 2 == 0 {
            let j = line(&ROWS, if side == 0 { k.v0 } else { k.v1 }, d[1])?;
            let left = (at[0] - k.u0).abs() < (k.u1 - at[0]).abs();
            let i = if left {
                line(&COLS, k.u0, -1.0)?
            } else {
                line(&COLS, k.u1, 1.0)?
            };
            (i, j, ROWS[j].half)
        } else {
            let i = line(&COLS, if side == 3 { k.u0 } else { k.u1 }, d[0])?;
            let top = (at[1] - k.v0).abs() < (k.v1 - at[1]).abs();
            let j = if top {
                line(&ROWS, k.v0, -1.0)?
            } else {
                line(&ROWS, k.v1, 1.0)?
            };
            (i, j, COLS[i].half)
        };
        if !self.roads.signalled([i, j]) {
            return None;
        }
        let edge = match side {
            0 => [at[0], k.v0 + 0.5],
            1 => [k.u1 - 0.5, at[1]],
            2 => [at[0], k.v1 - 0.5],
            _ => [k.u0 + 0.5, at[1]],
        };
        let w = half * 2.0 + 1.6;
        let to = [edge[0] + d[0] * w, edge[1] + d[1] * w];
        c.block_at(to[0], to[1])?;
        // 지하차도 어귀나 고가 기둥이 막는 곳은 건너지 않는다
        let clear = (1..12).all(|q| {
            let f = f64::from(q) / 12.0;
            let [x, z] = warp(edge[0] + d[0] * w * f, edge[1] + d[1] * w * f);
            c.strips_at(x, z, 0.6)
                .all(|(_, on)| (on.h - c.street_level(x, z).h) > 3.0)
        });
        clear.then_some(Plan::Cross {
            from: edge,
            to,
            node: [i, j],
            axis: (side % 2) ^ 1,
            go: false,
        })
    }

    /// `h`초 움직인다. `threats`는 가까운 차, `t`는 신호의 시각.
    pub fn step(
        &mut self,
        c: &City,
        threats: &[Threat],
        t: f64,
        h: f64,
        rnd: &mut dyn FnMut() -> f64,
    ) {
        self.struck.clear();
        for k in 0..self.people.len() {
            if !self.people[k].on {
                continue;
            }
            let mut q = self.people[k];
            self.react(k, &mut q, threats, rnd);
            let walk = self.intent(c, &mut q, t, h, rnd);
            if let Mood::Down(s) = q.mood {
                q.mood = if s > 4.5 {
                    Mood::Flee(3.0)
                } else {
                    Mood::Down(s + h)
                };
                let drag = (1.0 - 4.0 * h).max(0.0);
                if q.v[1] <= 0.0 {
                    q.v = [q.v[0] * drag, q.v[1], q.v[2] * drag];
                }
                q.v[1] -= 9.8 * h;
                q.speed = 0.0;
            } else {
                // 발걸음은 천천히 바뀐다
                let g = (h * 7.0).min(1.0);
                q.v[0] += (walk[0] - q.v[0]) * g;
                q.v[2] += (walk[1] - q.v[2]) * g;
                q.v[1] = 0.0;
                q.speed = hypot(q.v[0], q.v[2]);
                q.gait += q.speed * h;
                if q.speed > 0.25 {
                    let l = q.speed;
                    let turn = (h * 9.0).min(1.0);
                    let f = [
                        q.f[0] + (q.v[0] / l - q.f[0]) * turn,
                        q.f[1] + (q.v[2] / l - q.f[1]) * turn,
                    ];
                    let m = hypot(f[0], f[1]);
                    q.f = if m > 0.05 {
                        [f[0] / m, f[1] / m]
                    } else {
                        [-q.f[1], q.f[0]]
                    };
                }
            }
            q.p[0] += q.v[0] * h;
            q.p[2] += q.v[2] * h;
            let before = [q.p[0], q.p[2]];
            if !matches!(q.mood, Mood::Stand(_) | Mood::Wait) {
                c.push_ped(&mut q.p, &mut [0.0; 3]);
                if hypot(q.p[0] - before[0], q.p[2] - before[1]) > 0.0 {
                    // 기둥 옆으로 돌아간다
                    let side = [-q.f[1], q.f[0]];
                    q.p[0] += side[0] * h * 0.8;
                    q.p[2] += side[1] * h * 0.8;
                }
            }
            let g = c.street_level(q.p[0], q.p[2]);
            if matches!(q.mood, Mood::Down(_)) && q.v[1] != 0.0 {
                q.p[1] += q.v[1] * h;
                if q.p[1] < g.h {
                    (q.p[1], q.v[1]) = (g.h, 0.0);
                }
            } else {
                q.p[1] += (g.h - q.p[1]) * (h * 14.0).min(1.0);
            }
            q.road = g.spot == Spot::Road;
            self.people[k] = q;
        }
    }

    /// 다가오는 차를 보고 비키거나, 부딪혀 넘어진다.
    fn react(
        &mut self,
        k: usize,
        q: &mut Person,
        threats: &[Threat],
        rnd: &mut dyn FnMut() -> f64,
    ) {
        if matches!(q.mood, Mood::Down(_)) {
            return;
        }
        for t in threats {
            let (dx, dz) = (q.p[0] - t.p[0], q.p[2] - t.p[2]);
            let far = dx * dx + dz * dz;
            if far > 900.0 || (q.p[1] - t.p[1]).abs() > 2.2 {
                continue;
            }
            let along = dx * t.f[0] + dz * t.f[1];
            let side = dx * -t.f[1] + dz * t.f[0];
            let v = hypot(t.v[0], t.v[1]);
            if along.abs() < t.hl + R && side.abs() < t.hw + R {
                let rel = hypot(t.v[0] - q.v[0], t.v[1] - q.v[2]);
                if rel > 3.0 && v > 2.4 {
                    let k0 = 0.55 * (14.0 / v).min(1.0);
                    q.mood = Mood::Down(0.0);
                    q.v = [t.v[0] * k0, (v * 0.13).min(3.4), t.v[1] * k0];
                    self.struck.push((k, t.car));
                    return;
                }
                // 밀려나고, 차의 끝 쪽으로 돌아간다
                let s = if side >= 0.0 { 1.0 } else { -1.0 };
                let out = t.hw + R - side.abs();
                let e = if along >= 0.0 { 0.02 } else { -0.02 };
                q.p[0] += -t.f[1] * s * out + t.f[0] * e;
                q.p[2] += t.f[0] * s * out + t.f[1] * e;
                continue;
            }
            if t.calm || v < 4.0 || matches!(q.mood, Mood::Dash(_)) {
                continue;
            }
            // 차가 곧 지나갈 자리
            let dir = [t.v[0] / v, t.v[1] / v];
            let ahead = dx * dir[0] + dz * dir[1];
            let off = dx * -dir[1] + dz * dir[0];
            if ahead > 0.0 && ahead < v * 1.25 + 3.0 && off.abs() < t.hw + 1.5 {
                let s = if off.abs() < 0.15 {
                    if rnd() < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                } else {
                    off.signum()
                };
                q.mood = Mood::Dash(0.75);
                let run = 4.6;
                q.v = [-dir[1] * s * run, 0.0, dir[0] * s * run];
            } else if v > 14.0 && far < 90.0 && matches!(q.mood, Mood::Walk | Mood::Stand(_)) {
                q.mood = Mood::Flee(2.5);
            }
        }
    }

    /// 겁을 주는 소리나 사고. 가까운 사람들이 달아난다.
    pub fn scare(&mut self, p: [f64; 3], reach: f64) {
        for q in self.people.iter_mut().filter(|q| q.on) {
            if hypot(q.p[0] - p[0], q.p[2] - p[2]) < reach
                && matches!(q.mood, Mood::Walk | Mood::Stand(_) | Mood::Wait)
            {
                q.mood = Mood::Flee(5.0);
            }
        }
    }

    /// 가고 싶은 속도 `(vx, vz)`.
    fn intent(
        &self,
        c: &City,
        q: &mut Person,
        t: f64,
        h: f64,
        rnd: &mut dyn FnMut() -> f64,
    ) -> [f64; 2] {
        let mut run = 1.0_f64;
        match q.mood {
            Mood::Down(_) => return [0.0; 2],
            Mood::Stand(s) => {
                q.mood = if s > h {
                    Mood::Stand(s - h)
                } else {
                    Mood::Walk
                };
                return [0.0; 2];
            }
            Mood::Dash(s) => {
                q.mood = if s > h {
                    Mood::Dash(s - h)
                } else {
                    Mood::Flee(1.5)
                };
                return [q.v[0], q.v[2]];
            }
            Mood::Flee(s) => {
                q.mood = if s > h { Mood::Flee(s - h) } else { Mood::Walk };
                run = 2.6;
            }
            Mood::Wait | Mood::Walk => {}
        }
        let [u, v] = unwarp(q.p[0], q.p[2]);
        let goal = match q.plan {
            Plan::Side { b, side, fwd } => {
                let k = &c.blocks[b];
                let i = q.inset;
                // 변을 따라가는 방향과 남은 거리, 줄에서 벗어난 만큼
                let (dir, left, off) = match side {
                    0 if fwd => ([1.0, 0.0], k.u1 - i - u, k.v0 + i - v),
                    0 => ([-1.0, 0.0], u - k.u0 - i, k.v0 + i - v),
                    1 if fwd => ([0.0, 1.0], k.v1 - i - v, k.u1 - i - u),
                    1 => ([0.0, -1.0], v - k.v0 - i, k.u1 - i - u),
                    2 if fwd => ([-1.0, 0.0], u - k.u0 - i, k.v1 - i - v),
                    2 => ([1.0, 0.0], k.u1 - i - u, k.v1 - i - v),
                    _ if fwd => ([0.0, -1.0], v - k.v0 - i, k.u0 + i - u),
                    _ => ([0.0, 1.0], k.v1 - i - v, k.u0 + i - u),
                };
                let mark = ZEBRA - i;
                if left < 0.0 {
                    let side = if fwd { (side + 1) % 4 } else { (side + 3) % 4 };
                    q.plan = Plan::Side { b, side, fwd };
                    q.chosen = 0.0;
                } else if left < mark.max(0.3) && q.chosen == 0.0 {
                    q.chosen = 1.0;
                    if rnd() < 0.45 {
                        if let Some(p) = self.crossing(c, b, side, [u, v]) {
                            q.plan = p;
                        }
                    }
                }
                let lat = (off * 0.9).clamp(-1.2, 1.2);
                if side % 2 == 0 {
                    [dir[0], lat]
                } else {
                    [lat, dir[1]]
                }
            }
            Plan::Cross {
                from,
                to,
                node,
                axis,
                go,
            } => {
                let target = if go { to } else { from };
                let d = [target[0] - u, target[1] - v];
                let l = hypot(d[0], d[1]);
                let wide = hypot(to[0] - from[0], to[1] - from[1]);
                if !go {
                    if l < 0.45 {
                        let need = wide / (wide / 15.0).max(q.pace);
                        let red = (0..=3).all(|n| {
                            let at = t + need * f64::from(n) / 3.0;
                            [axis, axis + 2]
                                .iter()
                                .all(|&d| self.roads.light(node, d, at) == Light::Red)
                        });
                        if red {
                            q.plan = Plan::Cross {
                                from,
                                to,
                                node,
                                axis,
                                go: true,
                            };
                            q.mood = Mood::Walk;
                        } else {
                            q.mood = Mood::Wait;
                            // 길 건너를 본다
                            let [x, z] = warp(to[0], to[1]);
                            let l = hypot(x - q.p[0], z - q.p[2]).max(1e-6);
                            let g = (h * 4.0).min(1.0);
                            q.f = [
                                q.f[0] + ((x - q.p[0]) / l - q.f[0]) * g,
                                q.f[1] + ((z - q.p[2]) / l - q.f[1]) * g,
                            ];
                            let m = hypot(q.f[0], q.f[1]).max(1e-6);
                            q.f = [q.f[0] / m, q.f[1] / m];
                        }
                        return [0.0; 2];
                    }
                } else {
                    run = run.max(wide / 15.0 / q.pace);
                    if l < 0.6 {
                        // 새 블록의 가까운 변으로 이어 간다
                        if let Some(b) = c.block_at(u, v) {
                            let k = &c.blocks[b];
                            let gaps = [v - k.v0, k.u1 - u, k.v1 - v, u - k.u0];
                            let side = (0..4)
                                .min_by(|&a, &b| gaps[a].total_cmp(&gaps[b]))
                                .unwrap_or(0);
                            q.inset = 1.5 + rnd() * (k.walk - 2.6).clamp(0.4, 9.0);
                            q.plan = Plan::Side {
                                b,
                                side,
                                fwd: rnd() < 0.5,
                            };
                            q.chosen = 1.0;
                        }
                    }
                }
                [d[0] / l.max(1e-6), d[1] / l.max(1e-6)]
            }
        };
        let l = hypot(goal[0], goal[1]).max(1e-6);
        let ahead = warp(u + goal[0] / l, v + goal[1] / l);
        let d = [ahead[0] - q.p[0], ahead[1] - q.p[2]];
        let m = hypot(d[0], d[1]).max(1e-6);
        let speed = q.pace * run;
        [d[0] / m * speed, d[1] / m * speed]
    }

    /// 걷는 사람들끼리 겹치지 않게 살짝 비킨다.
    pub fn spread(&mut self) {
        for i in 0..self.people.len() {
            for j in 0..i {
                let (a, b) = (self.people[i], self.people[j]);
                if !a.on || !b.on {
                    continue;
                }
                let (dx, dz) = (a.p[0] - b.p[0], a.p[2] - b.p[2]);
                let d2 = dx * dx + dz * dz;
                if d2 > 0.36 || d2 < 1e-8 {
                    continue;
                }
                let d = d2.sqrt();
                let k = (0.6 - d) * 0.12 / d;
                // 마주 오면 오른쪽으로 비켜 간다
                let e = 0.02;
                self.people[i].p[0] += dx * k - a.f[1] * e;
                self.people[i].p[2] += dz * k + a.f[0] * e;
                self.people[j].p[0] -= dx * k + b.f[1] * e;
                self.people[j].p[2] -= dz * k - b.f[0] * e;
            }
        }
    }

    /// 몸이 도는 각도 (y축).
    pub fn yaw(q: &Person) -> f64 {
        atan2(-q.f[0], -q.f[1])
    }
}
