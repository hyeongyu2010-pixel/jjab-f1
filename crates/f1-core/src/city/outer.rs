//! 도심 바깥의 길: 순환 고속도로, 회전교차로와 나들목, 굽은 해안도로, 수로를 건너는 다리.
//!
//! 자유 주행의 도시에만 있다. 길의 모양은 [`Strip`]이고, 차로는 [`Course`]에 따로 적어
//! [`super::roads`]가 도심의 차로망에 잇는다.

use super::plan::round_path;
use super::plots::{Placed, ROAD_HALF};
use super::roads::Node;
use super::strip::{Strip, StripKind};
use super::{land, unwarp, warp};
use crate::jsmath::{atan2, cos, hypot, sin, smooth};

/// 북항 수로: 가운데 `u`, 반 너비, 안쪽 끝 `v`.
pub const CHANNEL: [f64; 3] = [1610.0, 52.0, -170.0];
/// 해온대교의 상판이 땅에서 솟은 높이.
pub const BRIDGE_H: f64 = 9.0;

/// 고속도로 가운데에서 한쪽 차도의 가운데까지.
const APART: f64 = 7.6;
const CARRIAGE: f64 = 5.6;
const RAMP: f64 = 3.3;
/// 나들목 회전교차로의 반지름과 해안 회전교차로의 반지름.
const BIG: f64 = 60.0;
const SMALL: f64 = 40.0;
const RING_HALF: f64 = 5.4;
/// 나들목에서 고속도로가 솟는 높이.
const RISE: f64 = 7.4;

/// 차로의 끝: 도심의 교차로거나 바깥의 갈림점이다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum End {
    /// 교차로와, 그 교차로를 떠나는 방향 ([`super::roads::DIRS`]).
    Grid(Node, usize),
    Fork(usize),
}

/// 바깥 차로 하나.
#[derive(Debug, Clone)]
pub struct Course {
    pub strip: usize,
    pub pts: Vec<[f64; 3]>,
    pub from: End,
    pub to: End,
    /// 도로 가운데에서 오른쪽으로 떨어진 거리.
    pub q: f64,
    pub limit: f64,
}

/// 회전교차로.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Round {
    pub c: [f64; 2],
    pub r: f64,
    pub name: &'static str,
}

#[derive(Debug, Clone, Default)]
pub struct Outer {
    pub courses: Vec<Course>,
    /// 이어지는 차로의 짝.
    pub joins: Vec<(usize, usize)>,
    pub forks: usize,
    pub rounds: Vec<Round>,
}

/// 회전교차로에 붙는 차로.
struct Arm {
    /// 서쪽에서 보아 반시계 방향으로 잰 각도.
    at: f64,
    /// 들어오는 차로면 참.
    enters: bool,
    course: usize,
}

struct Plan {
    strips: Vec<Strip>,
    base: usize,
    o: Outer,
}

fn length(p: &[[f64; 2]]) -> Vec<f64> {
    let mut s = vec![0.0];
    for w in p.windows(2) {
        s.push(s[s.len() - 1] + hypot(w[1][0] - w[0][0], w[1][1] - w[0][1]));
    }
    s
}

/// 약 4 m 간격으로 고르게 다시 나눈다.
pub(super) fn even(p: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let s = length(p);
    let total = s[s.len() - 1];
    let n = (total / 4.0).round().max(2.0) as usize;
    let mut k = 0;
    (0..=n)
        .map(|i| {
            let at = total * i as f64 / n as f64;
            while k + 2 < s.len() && s[k + 1] < at {
                k += 1;
            }
            let f = ((at - s[k]) / (s[k + 1] - s[k]).max(1e-9)).clamp(0.0, 1.0);
            std::array::from_fn(|c| p[k][c] + (p[k + 1][c] - p[k][c]) * f)
        })
        .collect()
}

/// 격자 좌표의 꺾은선 `[u, v, 반지름]`을 월드의 점으로.
fn draw(p: &[[f64; 3]]) -> Vec<[f64; 2]> {
    let p: Vec<[f64; 4]> = p.iter().map(|c| [c[0], c[1], c[2], 0.0]).collect();
    let dense: Vec<[f64; 2]> = round_path(&p, false, 2.0)
        .iter()
        .map(|q| warp(q[0], q[1]))
        .collect();
    even(&dense)
}

/// 월드의 점들을 지나는 매끄러운 곡선.
pub(super) fn curve(p: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let n = p.len();
    let mut out = Vec::new();
    for i in 0..n - 1 {
        let q = [
            p[i.saturating_sub(1)],
            p[i],
            p[i + 1],
            p[(i + 2).min(n - 1)],
        ];
        for j in 0..16 {
            let t = f64::from(j) / 16.0;
            let (t2, t3) = (t * t, t * t * t);
            out.push(std::array::from_fn(|c| {
                0.5 * (2.0 * q[1][c]
                    + (q[2][c] - q[0][c]) * t
                    + (2.0 * q[0][c] - 5.0 * q[1][c] + 4.0 * q[2][c] - q[3][c]) * t2
                    + (3.0 * q[1][c] - q[0][c] - 3.0 * q[2][c] + q[3][c]) * t3)
            }));
        }
    }
    out.push(p[n - 1]);
    even(&out)
}

/// 땅 높이. 수로 위에서는 물가의 높이를 쓴다.
fn ground(x: f64, z: f64) -> f64 {
    let [u, v] = unwarp(x, z);
    let over = CHANNEL[1] + 34.0;
    if (u - CHANNEL[0]).abs() < over {
        let h = |u: f64| {
            let [x, z] = warp(u, v);
            land(x, z, v)[0]
        };
        let (a, b) = (h(CHANNEL[0] - over), h(CHANNEL[0] + over));
        return a + (b - a) * ((u - CHANNEL[0]) / over * 0.5 + 0.5);
    }
    land(x, z, v)[0]
}

impl Plan {
    /// `p`를 따라 길을 놓는다. `lift`는 점 번호마다 땅에서 솟은 높이.
    fn lay(
        &mut self,
        name: &'static str,
        half: f64,
        one_way: bool,
        p: &[[f64; 2]],
        lift: impl Fn(usize) -> f64,
    ) -> usize {
        let k = self.base + self.strips.len();
        // 겹친 노면이 깜박이지 않게 조금씩 다른 높이에 둔다
        let up = 0.004 * (k % 5) as f64;
        let pts = p
            .iter()
            .enumerate()
            .map(|(i, q)| [q[0], ground(q[0], q[1]) + up + lift(i), q[1]])
            .collect();
        let mut s = Strip::new(name, StripKind::Deck, half, pts);
        s.one_way = one_way;
        self.strips.push(s);
        k
    }

    fn fork(&mut self) -> End {
        self.o.forks += 1;
        End::Fork(self.o.forks - 1)
    }

    /// 길 `k`의 점 `a`에서 `b`까지 (`a > b`면 거꾸로) 진행 방향 오른쪽 `q`의 차로.
    #[allow(clippy::too_many_arguments)]
    fn lane(
        &mut self,
        k: usize,
        a: usize,
        b: usize,
        q: f64,
        from: End,
        to: End,
        limit: f64,
    ) -> usize {
        let s = &self.strips[k - self.base];
        let pts = if a < b {
            (a..=b).map(|i| s.side(i, -q)).collect()
        } else {
            (b..=a).rev().map(|i| s.side(i, q)).collect()
        };
        self.o.courses.push(Course {
            strip: k,
            pts,
            from,
            to,
            q,
            limit,
        });
        self.o.courses.len() - 1
    }

    fn len(&self, k: usize) -> usize {
        self.strips[k - self.base].len()
    }

    /// 회전교차로를 놓고 팔들을 잇는다. 차는 반시계 방향으로 돈다.
    fn round(&mut self, c: [f64; 2], r: f64, name: &'static str, mut arms: Vec<Arm>) {
        let n = (std::f64::consts::TAU * r / 4.0).round() as usize;
        let ring: Vec<[f64; 2]> = (0..=n)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / n as f64;
                [c[0] + cos(a) * r, c[1] - sin(a) * r]
            })
            .collect();
        let k = self.lay(name, RING_HALF, true, &ring, |_| 0.0);
        self.o.rounds.push(Round { c, r, name });
        for a in &mut arms {
            a.at = a.at.rem_euclid(std::f64::consts::TAU);
        }
        arms.sort_by(|a, b| a.at.total_cmp(&b.at));
        // 갈림점이 겹치지 않게 벌린다
        for i in 1..arms.len() {
            arms[i].at = arms[i].at.max(arms[i - 1].at + 10.0 / r);
        }
        let forks: Vec<End> = arms.iter().map(|_| self.fork()).collect();
        let mut parts = Vec::new();
        for i in 0..arms.len() {
            let j = (i + 1) % arms.len();
            // 갈림점 앞뒤로 조금 비워 두고 그 사이는 이음길이 잇는다
            let gap = 4.0 / r;
            let a0 = arms[i].at + gap;
            let mut a1 = arms[j].at - gap;
            if a1 < a0 {
                a1 += std::f64::consts::TAU;
            }
            let m = ((a1 - a0) * r / 3.0).ceil().max(2.0) as usize;
            let pts = (0..=m)
                .map(|i| {
                    let a = a0 + (a1 - a0) * i as f64 / m as f64;
                    let (x, z) = (c[0] + cos(a) * (r + 1.2), c[1] - sin(a) * (r + 1.2));
                    [x, ground(x, z) + 0.02, z]
                })
                .collect();
            self.o.courses.push(Course {
                strip: k,
                pts,
                from: forks[i],
                to: forks[j],
                q: 1.2,
                limit: 9.5,
            });
            parts.push(self.o.courses.len() - 1);
        }
        for (i, arm) in arms.iter().enumerate() {
            let (before, after) = (parts[(i + arms.len() - 1) % arms.len()], parts[i]);
            self.o.joins.push((before, after));
            let q = &mut self.o.courses[arm.course];
            if arm.enters {
                q.to = forks[i];
                self.o.joins.push((arm.course, after));
            } else {
                q.from = forks[i];
                self.o.joins.push((before, arm.course));
            }
        }
    }
}

/// `c`에서 본 `p`의 각도 (0..2 pi).
fn angle(c: [f64; 2], p: [f64; 2]) -> f64 {
    atan2(c[1] - p[1], p[0] - c[0]).rem_euclid(std::f64::consts::TAU)
}

/// 두 방향 길의 끝이 회전교차로에 닿을 때, 나가는 차로와 들어오는 차로의 벌어진 각도.
fn spread(r: f64) -> f64 {
    11.0 / r
}

/// 바깥의 길을 모두 놓는다. `base`는 첫 길의 번호.
pub(super) fn build(base: usize, circuits: &[Placed]) -> (Vec<Strip>, Outer) {
    let mut p = Plan {
        strips: Vec::new(),
        base,
        o: Outer::default(),
    };
    // 고속도로의 가운데 선: 서쪽 해안에서 북쪽을 돌아 동쪽 해안까지
    let west = warp(-1800.0, 352.0);
    let east = warp(1800.0, 352.0);
    let mid = draw(&[
        [-1800.0, 352.0 - SMALL, 0.0],
        [-1800.0, -1340.0, 380.0],
        [1800.0, -1340.0, 380.0],
        [1800.0, 352.0 - SMALL, 0.0],
    ]);
    let s = length(&mid);
    let near = |c: [f64; 2]| {
        let d = |i: usize| hypot(mid[i][0] - c[0], mid[i][1] - c[1]);
        (0..mid.len())
            .min_by(|&a, &b| d(a).total_cmp(&d(b)))
            .unwrap_or(0)
    };
    // (가운데 자리, 도심 쪽 교차로와 방향, 도심 가장자리, 이름)
    let gates = [
        (
            [-1800.0, -340.0],
            [0, 4],
            2,
            [-1449.0, -340.0],
            "서해온 나들목",
        ),
        ([0.0, -1340.0], [8, 0], 3, [0.0, -969.0], "북해온 나들목"),
        (
            [1800.0, -340.0],
            [16, 4],
            0,
            [1449.0, -340.0],
            "동해온 나들목",
        ),
    ];
    let at: Vec<usize> = gates.iter().map(|g| near(warp(g.0[0], g.0[1]))).collect();
    let rise = |s0: f64| -> f64 {
        at.iter()
            .map(|&i| RISE * (1.0 - smooth(82.0, 238.0, (s0 - s[i]).abs())))
            .fold(0.0, f64::max)
    };
    let last = mid.len() - 1;
    let dir = |i: usize| {
        let (a, b) = (mid[i.saturating_sub(1)], mid[(i + 1).min(last)]);
        let l = hypot(b[0] - a[0], b[1] - a[1]);
        [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
    };
    let shift = |q: f64| -> Vec<[f64; 2]> {
        (0..=last)
            .map(|i| {
                let t = dir(i);
                [mid[i][0] - t[1] * q, mid[i][1] + t[0] * q]
            })
            .collect()
    };
    // 시계 방향 차도는 도심 쪽, 반시계 방향 차도는 바깥쪽
    let inner = p.lay("순환 고속도로", CARRIAGE, true, &shift(APART), |i| {
        rise(s[i])
    });
    let mut back = shift(-APART);
    back.reverse();
    let outer = p.lay("순환 고속도로", CARRIAGE, true, &back, |i| {
        rise(s[last - i])
    });

    // 나들목마다 램프 넷, 도심으로 가는 길, 회전교차로
    let cut = |d: f64| (d / 4.0).round() as usize;
    let mut arms: Vec<Vec<Arm>> = vec![Vec::new(), Vec::new(), Vec::new()];
    let mut ramps: Vec<[usize; 4]> = Vec::new();
    for (g, (_, node, out, edge, name)) in gates.iter().enumerate() {
        let i = at[g];
        let (c, t) = (mid[i], dir(i));
        let n = [-t[1], t[0]];
        let w = |x: f64, y: f64| [c[0] + t[0] * x + n[0] * y, c[1] + t[1] * x + n[1] * y];
        let shape = [
            [-280.0, 9.6],
            [-235.0, 11.4],
            [-185.0, 19.0],
            [-120.0, 28.5],
            [-56.0, 35.0],
        ];
        let mut four = [0; 4];
        for (k, (sx, sy, off)) in [
            (1.0, 1.0, true),
            (-1.0, 1.0, false),
            (-1.0, -1.0, true),
            (1.0, -1.0, false),
        ]
        .into_iter()
        .enumerate()
        {
            let mut q: Vec<[f64; 2]> = shape.iter().map(|q| w(q[0] * sx, q[1] * sy)).collect();
            if !off {
                q.reverse();
            }
            let q = curve(&q);
            let end = if off { q[q.len() - 1] } else { q[0] };
            let k0 = p.lay("램프", RAMP, true, &q, |_| 0.0);
            let m = p.len(k0) - 1;
            let hold = End::Fork(usize::MAX);
            let lane = if off {
                p.lane(k0, 4, m - 1, 0.0, hold, hold, 13.0)
            } else {
                p.lane(k0, 1, m - 4, 0.0, hold, hold, 13.0)
            };
            arms[g].push(Arm {
                at: angle(c, end) + if off { 0.1 } else { -0.1 },
                enters: off,
                course: lane,
            });
            four[k] = lane;
        }
        ramps.push(four);
        // 도심으로 가는 길: 도심 가장자리에서 회전교차로까지
        let to = w(0.0, BIG);
        let from = warp(edge[0], edge[1]);
        let half = [(from[0] + to[0]) * 0.5, (from[1] + to[1]) * 0.5];
        let [hu, hv] = unwarp(half[0], half[1]);
        let straight = if *out == 3 {
            warp(edge[0], hv)
        } else {
            warp(hu, edge[1])
        };
        let path = curve(&[from, straight, to]);
        let k = p.lay(name, 9.0, false, &path, |_| 0.0);
        let m = p.len(k) - 1;
        let hub = angle(c, to);
        for q in [2.3, 6.1] {
            let grid = End::Grid(*node, *out);
            let hold = End::Fork(usize::MAX);
            let a = p.lane(k, 0, m - 2, q, grid, hold, 17.0);
            let b = p.lane(k, m - 2, 0, q, hold, grid, 17.0);
            let wide = spread(BIG) + 0.02 * q;
            for (course, enters, sg) in [(a, true, 1.0), (b, false, -1.0)] {
                arms[g].push(Arm {
                    at: hub + sg * wide,
                    enters,
                    course,
                });
            }
        }
    }

    // 고속도로의 차로: 갈림점마다 끊는다
    let mut coast = [Vec::new(), Vec::new()];
    for (k, flip) in [(inner, false), (outer, true)] {
        // 갈림점의 점 번호와 (나가는 램프, 들어오는 램프)
        let mut cuts: Vec<(usize, Option<usize>, Option<usize>)> = Vec::new();
        for (g, &i) in at.iter().enumerate() {
            let i = if flip { last - i } else { i };
            let (off, on) = if flip {
                (ramps[g][2], ramps[g][3])
            } else {
                (ramps[g][0], ramps[g][1])
            };
            cuts.push((i - cut(276.0), Some(off), None));
            cuts.push((i + cut(276.0), None, Some(on)));
        }
        cuts.sort_by_key(|c| c.0);
        let hold = End::Fork(usize::MAX);
        let mut start = 3;
        let mut from = hold;
        let mut before: Vec<usize> = Vec::new();
        let mut merge: Option<usize> = None;
        for c in cuts.iter().map(Some).chain([None]) {
            let (end, to) = match c {
                Some(c) => (c.0 - 2, p.fork()),
                None => (last - 3, hold),
            };
            let now = [-1.9, 1.9].map(|q| p.lane(k, start, end, q, from, to, 26.0));
            for (a, b) in before.iter().zip(now) {
                p.o.joins.push((*a, b));
            }
            if let Some(r) = merge.take() {
                p.o.courses[r].to = from;
                p.o.joins.push((r, now[1]));
            }
            if before.is_empty() {
                coast[usize::from(flip)].push((now, false));
            }
            match c {
                Some(&(at, off, on)) => {
                    if let Some(r) = off {
                        p.o.courses[r].from = to;
                        p.o.joins.push((now[1], r));
                    }
                    merge = on;
                    (start, from) = (at + 2, to);
                }
                None => coast[usize::from(!flip)].push((now, true)),
            }
            before = now.to_vec();
        }
    }

    // 해안: 도심에서 회전교차로까지, 다시 굽은 길로 나들목의 바깥쪽까지
    for (side, c) in [(0usize, west), (1, east)] {
        let sg = if side == 0 { -1.0 } else { 1.0 };
        let mut round: Vec<Arm> = Vec::new();
        for (lanes, enters) in &coast[side] {
            for (j, &course) in lanes.iter().enumerate() {
                let q = &p.o.courses[course].pts;
                let e = if *enters { q[q.len() - 1] } else { q[0] };
                let turn = if *enters { 0.14 } else { -0.14 };
                // 나란한 두 차로가 서로 가로지르지 않게 순서를 준다
                let own = if (j == 1) == *enters { 0.05 } else { -0.05 };
                round.push(Arm {
                    at: angle(c, [e[0], e[2]]) + turn + own,
                    enters: *enters,
                    course,
                });
            }
        }
        let city = curve(&[
            warp(sg * 1449.0, 360.0),
            warp(sg * 1530.0, 360.0),
            warp(sg * 1690.0, 357.0),
            [c[0] - sg * SMALL, c[1]],
        ]);
        let len = length(&city);
        let mark = warp(CHANNEL[0], 358.0);
        let top = (0..city.len())
            .min_by(|&a, &b| {
                let d = |i: usize| hypot(city[i][0] - mark[0], city[i][1] - mark[1]);
                d(a).total_cmp(&d(b))
            })
            .unwrap_or(0);
        let high = |i: usize| BRIDGE_H * (1.0 - smooth(26.0, 148.0, (len[i] - len[top]).abs()));
        let name = if side == 0 {
            "서쪽 해안로"
        } else {
            "해온대교"
        };
        let k = p.lay(name, 9.0, false, &city, |i| {
            if side == 1 {
                high(i)
            } else {
                0.0
            }
        });
        let m = p.len(k) - 1;
        let (node, out) = if side == 0 { ([0, 9], 2) } else { ([16, 9], 0) };
        let hub = angle(c, city[city.len() - 1]);
        let hold = End::Fork(usize::MAX);
        for q in [2.3, 6.1] {
            let grid = End::Grid(node, out);
            let a = p.lane(k, 0, m - 2, q, grid, hold, 17.0);
            let b = p.lane(k, m - 2, 0, q, hold, grid, 17.0);
            let wide = spread(SMALL) + 0.03 * q;
            for (course, enters, sg) in [(a, true, 1.0), (b, false, -1.0)] {
                round.push(Arm {
                    at: hub + sg * wide,
                    enters,
                    course,
                });
            }
        }
        // 굽은 해안도로
        let g = if side == 0 { 0 } else { 2 };
        let (gc, gt) = (mid[at[g]], dir(at[g]));
        let gate = [gc[0] + gt[1] * BIG, gc[1] - gt[0] * BIG];
        let path = curve(&[
            [c[0] + sg * SMALL, c[1]],
            warp(sg * 1935.0, 338.0),
            warp(sg * 2050.0, 372.0),
            warp(sg * 2160.0, 318.0),
            warp(sg * 2150.0, 210.0),
            warp(sg * 2045.0, 130.0),
            warp(sg * 2035.0, 20.0),
            warp(sg * 2145.0, -70.0),
            warp(sg * 2170.0, -200.0),
            warp(sg * 2085.0, -310.0),
            warp(sg * 1960.0, -345.0),
            gate,
        ]);
        let k = p.lay("굽은 해안도로", 5.4, false, &path, |_| 0.0);
        let m = p.len(k) - 1;
        let a = p.lane(k, 2, m - 2, 2.4, hold, hold, 15.0);
        let b = p.lane(k, m - 2, 2, 2.4, hold, hold, 15.0);
        for (list, c, e, r, ab) in [
            (&mut round, c, path[0], SMALL, [b, a]),
            (&mut arms[g], gc, gate, BIG, [a, b]),
        ] {
            let hub = angle(c, e);
            for (course, enters, sg) in [(ab[0], true, 1.0), (ab[1], false, -1.0)] {
                list.push(Arm {
                    at: hub + sg * spread(r),
                    enters,
                    course,
                });
            }
        }
        let name = if side == 0 {
            "노을 로터리"
        } else {
            "해돋이 로터리"
        };
        p.round(c, SMALL, name, round);
    }
    for (g, list) in arms.into_iter().enumerate() {
        p.round(mid[at[g]], BIG, gates[g].4, list);
    }
    for c in circuits {
        let name = c.track.meta.name;
        let s = Strip::new(name, StripKind::Rural, ROAD_HALF, c.road.clone());
        p.strips.push(s);
    }
    (p.strips, p.o)
}
