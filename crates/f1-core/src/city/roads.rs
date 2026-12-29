//! 차로망과 신호등. 격자선과 층 도로에서 만들고, 벽이나 기둥에 걸리는 차로는 버린다.
//!
//! 모든 길은 월드 좌표의 점 목록이다. 우측통행이고, 옆 위치 `q`는 진행 방향의
//! 오른쪽이 +다.

use std::sync::{Arc, OnceLock};

use super::outer::End;
use super::plan::{Line, COLS, PROMENADE, ROWS};
use super::strip::{Strip, StripKind};
use super::{warp, City, Spot, CURB};
use crate::jsmath::hypot;

/// 교차로 상자에서 정지선까지, 차 앞 끝이 서는 거리.
const STOP: f64 = 8.8;
/// 점 간격.
const STEP: f64 = 3.0;

/// 바깥 길의 갈림점에 내어 주는 줄 수. 도심의 마지막 줄 다음부터 쓴다.
const FORKS: usize = 8;

/// 교차로 `(열, 행)`.
pub type Node = [usize; 2];

/// 진행 방향: 동, 남, 서, 북.
pub(super) const DIRS: [[f64; 2]; 4] = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    Straight,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Light {
    Green,
    Arrow,
    Yellow,
    Red,
}

/// 점마다 `[x, y, z, 누적 거리]`인 길.
#[derive(Debug, Clone, Default)]
pub struct Path {
    pub pts: Vec<[f64; 4]>,
    pub len: f64,
}

impl Path {
    fn new(p: &[[f64; 3]]) -> Path {
        let mut s = 0.0;
        let mut pts: Vec<[f64; 4]> = Vec::with_capacity(p.len());
        for q in p {
            if let Some(l) = pts.last() {
                s += hypot(q[0] - l[0], q[2] - l[2]);
            }
            pts.push([q[0], q[1], q[2], s]);
        }
        Path { pts, len: s }
    }

    /// 거리 `s`의 자리와 진행 방향 `([x, y, z], [tx, tz])`.
    pub fn at(&self, s: f64) -> ([f64; 3], [f64; 2]) {
        let n = self.pts.len();
        let i = self.pts.partition_point(|p| p[3] <= s).clamp(1, n - 1) - 1;
        let (a, b) = (self.pts[i], self.pts[i + 1]);
        let l = (b[3] - a[3]).max(1e-6);
        let f = ((s - a[3]) / l).clamp(0.0, 1.0);
        let dir = |i: usize| {
            let (a, b) = (self.pts[i.saturating_sub(1)], self.pts[(i + 1).min(n - 1)]);
            let l = hypot(b[0] - a[0], b[2] - a[2]).max(1e-6);
            [(b[0] - a[0]) / l, (b[2] - a[2]) / l]
        };
        let (ta, tb) = (dir(i), dir(i + 1));
        let t = [ta[0] + (tb[0] - ta[0]) * f, ta[1] + (tb[1] - ta[1]) * f];
        let l = hypot(t[0], t[1]).max(1e-6);
        (
            std::array::from_fn(|k| a[k] + (b[k] - a[k]) * f),
            [t[0] / l, t[1] / l],
        )
    }
}

/// 두 교차로를 잇는 차로 하나.
#[derive(Debug, Clone)]
pub struct Lane {
    pub path: Path,
    pub from: Node,
    pub to: Node,
    /// [`DIRS`]의 번호: 떠날 때와 닿을 때.
    pub out: usize,
    pub into: usize,
    pub q: f64,
    /// 제한 속도 (m/s).
    pub limit: f64,
    /// 고가나 지하차도.
    pub strip: Option<usize>,
    /// 이어지는 [`Link`]들.
    pub next: Vec<usize>,
}

/// 교차로 안의 길.
#[derive(Debug, Clone)]
pub struct Link {
    pub path: Path,
    pub from: usize,
    pub to: usize,
    pub node: Node,
    pub turn: Turn,
    pub limit: f64,
    /// 이 길과 만나는 다른 길과, 차가 그 길의 어디를 지나야 이 길이 비는지.
    pub cross: Vec<(usize, f64)>,
}

/// 신호등 머리 하나.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Head {
    pub node: Node,
    /// 이 신호를 보는 차의 진행 방향.
    pub dir: usize,
    pub p: [f64; 3],
    /// 차가 오는 쪽을 보는 방향 `(x, z)`.
    pub face: [f64; 2],
    /// 기둥 밑.
    pub pole: [f64; 3],
}

#[derive(Debug, Clone, Default)]
pub struct Roads {
    pub lanes: Vec<Lane>,
    pub links: Vec<Link>,
    /// 교차로마다 만나는 길의 수 (`COLS * 행 + 열`).
    arms: Vec<u8>,
    pub heads: Vec<Head>,
    /// [`Roads::link`] 전에 붙인 바깥 차로의 수.
    courses: usize,
    /// 지도에 그릴 거리.
    pub streets: Vec<Street>,
}

/// 거리 한 조각의 가운데 선.
#[derive(Debug, Clone)]
pub struct Street {
    pub pts: Vec<[f64; 2]>,
    pub half: f64,
    pub strip: Option<usize>,
}

/// 신호 한 바퀴의 절반: 직진과 우회전, 이어서 좌회전.
const GO: f64 = 14.0;
const YELLOW: f64 = 3.0;
const CLEAR: f64 = 1.5;
const LEFT: f64 = 6.0;
const HALF: f64 = GO + YELLOW + CLEAR + LEFT + YELLOW + CLEAR;

/// `(열 방향인지)` 축의 차로 위치. `strip`이면 가운데를 층 도로에 내준 대로다.
fn lanes_of(half: f64, strip: bool) -> &'static [f64] {
    if half > 14.0 {
        if strip {
            &[11.05, 14.75]
        } else {
            &[1.8, 6.2, 11.05, 14.75]
        }
    } else if half > 7.0 {
        &[1.7, 5.0]
    } else {
        &[3.2]
    }
}

fn line(axis: usize, n: usize) -> Line {
    if axis == 0 {
        COLS[n]
    } else {
        ROWS[n]
    }
}

pub fn roads() -> Arc<Roads> {
    static ROADS: OnceLock<Arc<Roads>> = OnceLock::new();
    ROADS
        .get_or_init(|| Arc::new(Roads::new(&super::open())))
        .clone()
}

impl Roads {
    fn new(c: &City) -> Roads {
        let mut r = Roads {
            arms: vec![0; COLS.len() * (ROWS.len() + FORKS)],
            courses: 0,
            ..Roads::default()
        };
        for j in 0..ROWS.len() {
            for i in 0..COLS.len() {
                if i + 1 < COLS.len() && street(c, [i, j], 0) {
                    r.street(c, [i, j], 0);
                }
                if j + 1 < ROWS.len() && street(c, [i, j], 1) {
                    r.street(c, [i, j], 1);
                }
            }
        }
        for (k, s) in c.strips.iter().enumerate() {
            if s.kind != StripKind::Rural && k < 2 {
                r.strip(k, s);
            }
        }
        r.lanes.retain(|l| clear(c, &l.path));
        r.outer(c);
        r.link(c);
        r.crossings();
        r.count();
        r.heads(c);
        r
    }

    /// 격자 거리 한 조각의 양방향 차로.
    fn street(&mut self, c: &City, n: Node, axis: usize) {
        let mut m = n;
        m[axis] += 1;
        let along = |k: Node| line(axis, k[axis]);
        let cross = line(1 - axis, n[1 - axis]);
        let (a, b) = (along(n), along(m));
        let (s0, s1) = (a.at + a.half, b.at - b.half);
        let mid = (s0 + s1) * 0.5;
        // 가운데를 고가나 지하차도가 지나는지
        let mw = if axis == 0 {
            warp(mid, cross.at)
        } else {
            warp(cross.at, mid)
        };
        let strip = c.strips_at(mw[0], mw[1], 0.0).next().is_some();
        self.streets.push(Street {
            pts: (0..=12)
                .map(|k| {
                    let s = a.at + (b.at - a.at) * f64::from(k) / 12.0;
                    if axis == 0 {
                        warp(s, cross.at)
                    } else {
                        warp(cross.at, s)
                    }
                })
                .collect(),
            half: cross.half,
            strip: None,
        });
        for back in [false, true] {
            let dir = axis + if back { 2 } else { 0 };
            let d = DIRS[dir];
            for &q in lanes_of(cross.half, strip) {
                let count = ((s1 - s0) / STEP).ceil() as usize;
                let pts: Vec<[f64; 3]> = (0..=count)
                    .map(|k| {
                        let f = k as f64 / count as f64;
                        let s = if back {
                            s1 + (s0 - s1) * f
                        } else {
                            s0 + (s1 - s0) * f
                        };
                        // 오른쪽은 (-dv, du)
                        let (u, v) = if axis == 0 {
                            (s, cross.at + d[0] * q)
                        } else {
                            (cross.at - d[1] * q, s)
                        };
                        let [x, z] = warp(u, v);
                        [x, c.street_level(x, z).h, z]
                    })
                    .collect();
                let (from, to) = if back { (m, n) } else { (n, m) };
                self.lanes.push(Lane {
                    path: Path::new(&pts),
                    from,
                    to,
                    out: dir,
                    into: dir,
                    q,
                    limit: if cross.half > 7.0 { 15.5 } else { 11.5 },
                    strip: None,
                    next: Vec::new(),
                });
            }
        }
    }

    /// 층 도로의 차로. 양 끝에서 가장 가까운 교차로에 붙인다.
    fn strip(&mut self, k: usize, s: &Strip) {
        let end = |i: usize, sg: f64| -> (Node, usize) {
            let p = s.p[i];
            let [u, v] = super::unwarp(p[0], p[2]);
            // 도로를 따라 바깥으로 나가면서 만나는 교차로
            let t = [s.t[i][0] * sg, s.t[i][1] * sg];
            let dir = (0..4)
                .max_by(|&a, &b| {
                    let f = |d: usize| DIRS[d][0] * t[0] + DIRS[d][1] * t[1];
                    f(a).total_cmp(&f(b))
                })
                .expect("direction");
            let axis = dir % 2;
            let near = |lines: &[Line], at: f64, fwd: f64| {
                (0..lines.len())
                    .filter(|&i| fwd == 0.0 || (lines[i].at - at) * fwd > 0.0)
                    .min_by(|&a, &b| {
                        (lines[a].at - at)
                            .abs()
                            .total_cmp(&(lines[b].at - at).abs())
                    })
                    .expect("line")
            };
            let (fu, fv) = if axis == 0 {
                (DIRS[dir][0], 0.0)
            } else {
                (0.0, DIRS[dir][1])
            };
            ([near(&COLS, u, fu), near(&ROWS, v, fv)], dir)
        };
        let last = s.len() - 1;
        self.streets.push(Street {
            pts: s.p.iter().step_by(3).map(|p| [p[0], p[2]]).collect(),
            half: s.half,
            strip: Some(k),
        });
        let ((a, da), (b, db)) = (end(0, -1.0), end(last, 1.0));
        for back in [false, true] {
            for q in [2.3, 6.1] {
                let mut pts: Vec<[f64; 3]> = (0..=last)
                    .map(|i| s.side(i, if back { q } else { -q }))
                    .collect();
                if back {
                    pts.reverse();
                }
                // 층 도로 끝과 교차로 상자 사이의 땅을 잇는다
                let (from, to) = if back { (b, a) } else { (a, b) };
                let (out, into) = if back {
                    ((db + 2) % 4, da)
                } else {
                    ((da + 2) % 4, db)
                };
                pts.insert(0, box_edge(from, out, true, q));
                pts.push(box_edge(to, into, false, q));
                self.lanes.push(Lane {
                    path: Path::new(&pts),
                    from,
                    to,
                    out,
                    into,
                    q,
                    limit: 21.0,
                    strip: Some(k),
                    next: Vec::new(),
                });
            }
        }
    }

    /// 도심 바깥의 차로.
    fn outer(&mut self, c: &City) {
        let fork = |k: usize| -> Node { [k % COLS.len(), ROWS.len() + k / COLS.len()] };
        assert!(c.outer.forks <= COLS.len() * FORKS);
        for s in &c.strips[2..] {
            self.streets.push(Street {
                pts: s
                    .p
                    .iter()
                    .step_by(3)
                    .chain(s.p.last())
                    .map(|p| [p[0], p[2]])
                    .collect(),
                half: s.half,
                strip: None,
            });
        }
        for q in &c.outer.courses {
            let mut pts = q.pts.clone();
            let (from, out) = match q.from {
                End::Fork(k) => (fork(k), 0),
                End::Grid(n, d) => {
                    pts[0] = box_edge(n, d, true, q.q);
                    (n, d)
                }
            };
            let (to, into) = match q.to {
                End::Fork(k) => (fork(k), 0),
                End::Grid(n, d) => {
                    let last = pts.len() - 1;
                    pts[last] = box_edge(n, (d + 2) % 4, false, q.q);
                    (n, (d + 2) % 4)
                }
            };
            self.lanes.push(Lane {
                path: Path::new(&pts),
                from,
                to,
                out,
                into,
                q: q.q,
                limit: q.limit,
                strip: Some(q.strip),
                next: Vec::new(),
            });
        }
        self.courses = c.outer.courses.len();
    }

    /// 교차로 안의 길을 잇고, 막다른 차로를 버린다.
    fn link(&mut self, c: &City) {
        let mut links: Vec<Link> = Vec::new();
        let n = self.lanes.len();
        let first = n - self.courses;
        let grid = |n: Node| n[1] < ROWS.len();
        let join = |a: usize, b: usize, turn: Turn| -> Option<Link> {
            let (la, lb) = (&self.lanes[a], &self.lanes[b]);
            let path = bend(c, &la.path, &lb.path);
            clear(c, &path).then(|| Link {
                path,
                from: a,
                to: b,
                node: la.to,
                turn,
                limit: match turn {
                    Turn::Straight => la.limit.min(lb.limit),
                    Turn::Left => 7.5,
                    Turn::Right => 5.0,
                },
                cross: Vec::new(),
            })
        };
        for &(a, b) in &c.outer.joins {
            let (la, lb) = (&self.lanes[first + a], &self.lanes[first + b]);
            links.push(Link {
                path: bend(c, &la.path, &lb.path),
                from: first + a,
                to: first + b,
                node: la.to,
                turn: Turn::Straight,
                limit: la.limit.min(lb.limit),
                cross: Vec::new(),
            });
        }
        for a in 0..n {
            let la = &self.lanes[a];
            if !grid(la.to) {
                continue;
            }
            // 같은 방향으로 이 교차로에 닿는 차로들
            let q_in: Vec<f64> = self
                .lanes
                .iter()
                .filter(|l| l.to == la.to && l.into == la.into)
                .map(|l| l.q)
                .collect();
            let inner = q_in.iter().copied().fold(f64::MAX, f64::min);
            let outer = q_in.iter().copied().fold(f64::MIN, f64::max);
            // 길이 꺾이기만 하는 곳에서는 모든 차로가 나란히 돈다
            let leads = |d: usize| {
                let out = (la.into + d) % 4;
                self.lanes.iter().any(|l| l.from == la.to && l.out == out)
            };
            let ends = !leads(0) && leads(1) != leads(3);
            for (turn, out) in [
                (Turn::Straight, la.into),
                (Turn::Left, (la.into + 3) % 4),
                (Turn::Right, (la.into + 1) % 4),
            ] {
                let beside =
                    turn == Turn::Left && la.q > inner || turn == Turn::Right && la.q < outer;
                if beside && !ends {
                    continue;
                }
                let exits: Vec<usize> = (0..n)
                    .filter(|&b| self.lanes[b].from == la.to && self.lanes[b].out == out)
                    .collect();
                let q = |b: &&usize| self.lanes[**b].q;
                let to = match turn {
                    _ if turn == Turn::Straight || ends => {
                        // 가장 가까운 차로. 같은 거리면 안쪽
                        let near = exits
                            .iter()
                            .min_by(|a, b| (q(a) - la.q).abs().total_cmp(&(q(b) - la.q).abs()));
                        near.copied()
                    }
                    Turn::Left => exits.iter().min_by(|a, b| q(a).total_cmp(&q(b))).copied(),
                    _ => exits.iter().max_by(|a, b| q(a).total_cmp(&q(b))).copied(),
                };
                let Some(b) = to else { continue };
                links.extend(join(a, b, turn));
            }
        }
        // 짝이 없어 남은 차로는 가장 가까운 차로와 잇는다
        for k in 0..n {
            for back in [false, true] {
                let l = &self.lanes[k];
                if !grid(if back { l.from } else { l.to }) {
                    continue;
                }
                if links.iter().any(|l| k == if back { l.to } else { l.from }) {
                    continue;
                }
                let mut near: Vec<(f64, usize, usize, Turn)> = (0..n)
                    .filter_map(|o| {
                        let (a, b) = if back { (o, k) } else { (k, o) };
                        let (la, lb) = (&self.lanes[a], &self.lanes[b]);
                        let turn = match (lb.out + 4 - la.into) % 4 {
                            0 => Turn::Straight,
                            1 => Turn::Right,
                            3 => Turn::Left,
                            _ => return None,
                        };
                        (la.to == lb.from).then(|| ((la.q - lb.q).abs(), a, b, turn))
                    })
                    .collect();
                near.sort_by(|a, b| a.0.total_cmp(&b.0));
                links.extend(
                    near.into_iter()
                        .find_map(|(_, a, b, turn)| join(a, b, turn)),
                );
            }
        }
        // 나갈 곳이나 들어올 곳이 없는 차로를 되풀이해서 버린다
        let mut keep = vec![true; n];
        loop {
            let live = |l: &Link, keep: &[bool]| keep[l.from] && keep[l.to];
            let mut drop = None;
            for a in (0..n).filter(|&a| keep[a]) {
                if !links.iter().any(|l| l.from == a && live(l, &keep))
                    || !links.iter().any(|l| l.to == a && live(l, &keep))
                {
                    drop = Some(a);
                    break;
                }
            }
            match drop {
                Some(a) => keep[a] = false,
                None => break,
            }
        }
        let mut map = vec![usize::MAX; n];
        let mut lanes = Vec::new();
        for (a, l) in std::mem::take(&mut self.lanes).into_iter().enumerate() {
            if keep[a] {
                map[a] = lanes.len();
                lanes.push(l);
            }
        }
        self.lanes = lanes;
        for mut l in links {
            if !keep[l.from] || !keep[l.to] {
                continue;
            }
            (l.from, l.to) = (map[l.from], map[l.to]);
            self.lanes[l.from].next.push(self.links.len());
            self.links.push(l);
        }
    }

    /// 교차로마다 서로 만나는 길을 찾는다. 같은 차로에서 갈라지는 길은 빼고.
    fn crossings(&mut self) {
        const NEAR: f64 = 2.5;
        let mut nodes = vec![Vec::new(); self.arms.len()];
        for (k, l) in self.links.iter().enumerate() {
            nodes[Self::key(l.node)].push(k);
        }
        for node in &nodes {
            for &a in node {
                let cross = node
                    .iter()
                    .filter(|&&b| self.links[b].from != self.links[a].from)
                    .filter_map(|&b| {
                        let (la, lb) = (&self.links[a].path, &self.links[b].path);
                        let meets = |q: &&[f64; 4]| {
                            la.pts.iter().any(|p| {
                                let (dx, dz) = (p[0] - q[0], p[2] - q[2]);
                                dx * dx + dz * dz < NEAR * NEAR && (p[1] - q[1]).abs() < 2.5
                            })
                        };
                        lb.pts.iter().rev().find(meets).map(|q| (b, q[3] + 1.0))
                    })
                    .collect();
                self.links[a].cross = cross;
            }
        }
    }

    fn count(&mut self) {
        let mut seen = vec![0u8; self.arms.len()];
        for l in &self.lanes {
            seen[Self::key(l.from)] |= 1 << l.out;
            seen[Self::key(l.to)] |= 1 << ((l.into + 2) % 4);
        }
        self.arms = seen.iter().map(|m| m.count_ones() as u8).collect();
    }

    fn key(n: Node) -> usize {
        n[1] * COLS.len() + n[0]
    }

    /// 신호등이 있는 교차로인지.
    pub fn signalled(&self, n: Node) -> bool {
        n[1] < ROWS.len() && self.arms[Self::key(n)] >= 3
    }

    /// `dir`로 가는 차가 시각 `t`에 보는 신호. 시각만의 함수라 화면과 차가 늘 같다.
    pub fn light(&self, n: Node, dir: usize, t: f64) -> Light {
        let shift = (n[0] * 17 + n[1] * 29) as f64;
        let t = (t + shift).rem_euclid(2.0 * HALF) - HALF * (dir % 2) as f64;
        if t < 0.0 || t >= HALF {
            return Light::Red;
        }
        let left = GO + YELLOW + CLEAR;
        if t < GO {
            Light::Green
        } else if t < GO + YELLOW {
            Light::Yellow
        } else if t < left {
            Light::Red
        } else if t < left + LEFT {
            Light::Arrow
        } else if t < left + LEFT + YELLOW {
            Light::Yellow
        } else {
            Light::Red
        }
    }

    /// 이 길로 들어가도 되는지: 신호가 막으면 `Some(노란불인지)`.
    pub fn held(&self, l: &Link, t: f64) -> Option<bool> {
        if !self.signalled(l.node) {
            return None;
        }
        let dir = self.lanes[l.from].into;
        match (self.light(l.node, dir, t), l.turn) {
            (Light::Green, Turn::Straight | Turn::Right) | (Light::Arrow, Turn::Left) => None,
            (Light::Yellow, _) => Some(true),
            _ => Some(false),
        }
    }

    fn heads(&mut self, c: &City) {
        for (j, cv) in ROWS.iter().enumerate() {
            for (i, cu) in COLS.iter().enumerate() {
                if !self.signalled([i, j]) {
                    continue;
                }
                for (dir, d) in DIRS.iter().enumerate() {
                    let q: Vec<f64> = self
                        .lanes
                        .iter()
                        .filter(|l| l.to == [i, j] && l.into == dir)
                        .map(|l| l.q)
                        .collect();
                    if q.is_empty() {
                        continue;
                    }
                    let q = q.iter().sum::<f64>() / q.len() as f64;
                    let (along, across) = if dir % 2 == 0 {
                        (cu.half, cv.half)
                    } else {
                        (cv.half, cu.half)
                    };
                    let at = |s: f64, q: f64| {
                        let [x, z] = warp(cu.at + d[0] * s - d[1] * q, cv.at + d[1] * s + d[0] * q);
                        [x, z]
                    };
                    // 건너편 오른쪽 모퉁이의 기둥에서 팔을 뻗는다
                    let (h, p) = (at(along + 3.4, q), at(along + 3.4, across + 2.0));
                    let b = at(0.0, q);
                    let l = hypot(b[0] - h[0], b[1] - h[1]);
                    let y = c.street_level(p[0], p[1]).h;
                    self.heads.push(Head {
                        node: [i, j],
                        dir,
                        p: [h[0], y - CURB + 5.7, h[1]],
                        face: [(b[0] - h[0]) / l, (b[1] - h[1]) / l],
                        pole: [p[0], y, p[1]],
                    });
                }
            }
        }
    }

    /// 정지선에서 차 앞 끝이 설 자리 (차로 끝에서 잰 거리).
    pub const STOP: f64 = STOP;

    /// `from`에서 `to`까지 차로를 따라가는 가장 짧은 길의 점들.
    pub fn route(&self, from: [f64; 3], to: [f64; 2]) -> Vec<[f64; 2]> {
        let (a, s) = self.nearest(from);
        let y = super::land(to[0], to[1], super::unwarp(to[0], to[1])[1])[0];
        let (b, e) = self.nearest([to[0], y, to[1]]);
        let flat = |p: &[f64; 4]| [p[0], p[2]];
        let part = |k: usize, s0: f64, s1: f64| {
            let p = &self.lanes[k].path.pts;
            p.iter().filter(move |p| p[3] >= s0 && p[3] <= s1).map(flat)
        };
        if a == b && e >= s {
            return part(a, s, e).collect();
        }
        // 차로 끝까지의 거리로 찾는 다익스트라
        let mut cost = vec![f64::MAX; self.lanes.len()];
        let mut back = vec![usize::MAX; self.lanes.len()];
        let mut open = std::collections::BTreeSet::new();
        let key = |v: f64| (v * 100.0) as u64;
        cost[a] = self.lanes[a].path.len - s;
        open.insert((key(cost[a]), a));
        while let Some((_, k)) = open.pop_first() {
            if k == b && back[b] != usize::MAX {
                break;
            }
            for &l in &self.lanes[k].next {
                let l = &self.links[l];
                let c = cost[k] + l.path.len + self.lanes[l.to].path.len;
                if c < cost[l.to] || l.to == b && back[b] == usize::MAX {
                    open.remove(&(key(cost[l.to]), l.to));
                    cost[l.to] = c;
                    back[l.to] = k;
                    open.insert((key(c), l.to));
                }
            }
        }
        if back[b] == usize::MAX {
            return Vec::new();
        }
        let mut chain = vec![b];
        let mut k = back[b];
        while k != a && chain.len() < self.lanes.len() {
            chain.push(k);
            k = back[k];
        }
        let mut out: Vec<[f64; 2]> = part(a, s, f64::MAX).collect();
        for (n, &k) in chain.iter().rev().enumerate() {
            let end = if n + 1 == chain.len() { e } else { f64::MAX };
            out.extend(part(k, 0.0, end));
        }
        out
    }

    /// 가장 가까운 차로 위의 자리 `(차로, s)`. 높이도 함께 본다.
    pub fn nearest(&self, p: [f64; 3]) -> (usize, f64) {
        let mut best = (0, 0.0, f64::MAX);
        for (k, l) in self.lanes.iter().enumerate() {
            for q in &l.path.pts {
                let d = hypot(q[0] - p[0], q[2] - p[2]) + (q[1] - p[1]).abs() * 6.0;
                if d < best.2 {
                    best = (k, q[3], d);
                }
            }
        }
        (best.0, best.1)
    }
}

/// 교차로 상자의 가장자리에서 `dir`로 가는 차로 `q`의 자리. 떠나는 쪽이거나 닿는 쪽이다.
fn box_edge(n: Node, dir: usize, leaves: bool, q: f64) -> [f64; 3] {
    let d = DIRS[dir];
    let (cu, cv) = (COLS[n[0]], ROWS[n[1]]);
    let sg = if leaves { 1.0 } else { -1.0 };
    let [x, z] = warp(
        cu.at + sg * d[0] * cu.half - d[1] * q,
        cv.at + sg * d[1] * cv.half + d[0] * q,
    );
    [x, super::land(x, z, cv.at)[0], z]
}

/// `n`에서 `axis` 방향으로 다음 교차로까지 거리가 있는지 (묶은 블록이면 없다).
pub(super) fn street(c: &City, n: Node, axis: usize) -> bool {
    let cell = |i: i64, j: i64| -> Option<usize> {
        if i < 0 || j < 0 || i as usize + 1 >= COLS.len() || j as usize >= ROWS.len() {
            return None;
        }
        let (i, j) = (i as usize, j as usize);
        let u = (COLS[i].at + COLS[i + 1].at) * 0.5;
        let v = ROWS
            .get(j + 1)
            .map_or(PROMENADE - 40.0, |l| (ROWS[j].at + l.at) * 0.5);
        c.block_at(u, v)
    };
    let (i, j) = (n[0] as i64, n[1] as i64);
    let (a, b) = if axis == 0 {
        (cell(i, j - 1), cell(i, j))
    } else {
        (cell(i - 1, j), cell(i, j))
    };
    a.is_none() || a != b
}

/// 두 차로의 끝과 시작을 잇는 매끄러운 길.
fn bend(c: &City, a: &Path, b: &Path) -> Path {
    let (p, t) = a.at(a.len);
    let (q, u) = b.at(0.0);
    let d = hypot(q[0] - p[0], q[2] - p[2]);
    let cos = t[0] * u[0] + t[1] * u[1];
    let k = d * if cos > 0.7 { 0.36 } else { 0.39 };
    let ctl = [
        [p[0], p[2]],
        [p[0] + t[0] * k, p[2] + t[1] * k],
        [q[0] - u[0] * k, q[2] - u[1] * k],
        [q[0], q[2]],
    ];
    let n = (d / 1.5).ceil().max(6.0) as usize;
    let pts: Vec<[f64; 3]> = (0..=n)
        .map(|i| {
            let f = i as f64 / n as f64;
            let g = 1.0 - f;
            let w = [g * g * g, 3.0 * g * g * f, 3.0 * g * f * f, f * f * f];
            let at = |k: usize| (0..4).map(|m| ctl[m][k] * w[m]).sum::<f64>();
            let (x, z) = (at(0), at(1));
            let y = p[1] + (q[1] - p[1]) * f;
            [x, c.ground(x, z, y).h, z]
        })
        .collect();
    Path::new(&pts)
}

/// 차가 이 길로 지나갈 수 있는지: 차도 위이고 벽이나 기둥에 걸리지 않는다.
fn clear(c: &City, p: &Path) -> bool {
    p.pts.iter().all(|p| {
        let g = c.ground(p[0], p[2], p[1]);
        let level = (g.h - p[1]).abs() < 0.35 && matches!(g.spot, Spot::Road | Spot::Strip(_));
        let (y0, y1) = (p[1] + 0.3, p[1] + 2.4);
        level
            && c.walls_at(p[0], p[2]).all(|w| {
                w.y0 > y1 || w.y1 < y0 || super::solid::to_segment([p[0], p[2]], w.a, w.b).0 > 1.25
            })
            && c.posts_at(p[0], p[2])
                .all(|q| q.y0 > y1 || q.y1 < y0 || hypot(q.p[0] - p[0], q.p[1] - p[2]) > q.r + 1.2)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_lane_reaches_every_lane() {
        let r = roads();
        let n = r.lanes.len();
        println!("lanes {n} links {} heads {}", r.links.len(), r.heads.len());
        assert!(n > 700, "{n}");
        for back in [false, true] {
            let mut seen = vec![false; n];
            let mut todo = vec![0];
            while let Some(a) = todo.pop() {
                if std::mem::replace(&mut seen[a], true) {
                    continue;
                }
                for l in &r.links {
                    let (f, t) = if back { (l.to, l.from) } else { (l.from, l.to) };
                    if f == a {
                        todo.push(t);
                    }
                }
            }
            let lost: Vec<_> = (0..n)
                .filter(|&a| !seen[a])
                .map(|a| (r.lanes[a].from, r.lanes[a].to))
                .collect();
            assert!(lost.is_empty(), "{back} {lost:?}");
        }
        // 고가와 지하차도가 양방향으로 이어진다
        for k in 0..2 {
            let strip: Vec<_> = r.lanes.iter().filter(|l| l.strip == Some(k)).collect();
            assert_eq!(strip.len(), 4, "strip {k}");
        }
    }

    #[test]
    fn routes_follow_the_lanes() {
        let r = roads();
        let c = super::super::open();
        let at = |u, v| {
            let [x, z] = warp(u, v);
            [x, c.street_level(x, z).h, z]
        };
        for (a, b) in [
            (at(-1235.0, -700.0), at(1445.0, 100.0)),
            (at(100.0, 365.0), at(-480.0, -300.0)),
            (at(100.0, 365.0), at(80.0, 365.0)),
        ] {
            let p = r.route(a, [b[0], b[2]]);
            let end = p[p.len() - 1];
            assert!(hypot(p[0][0] - a[0], p[0][1] - a[2]) < 12.0);
            assert!(hypot(end[0] - b[0], end[1] - b[2]) < 12.0, "{end:?} {b:?}");
            for w in p.windows(2) {
                let d = hypot(w[1][0] - w[0][0], w[1][1] - w[0][1]);
                assert!(d < 60.0, "{d}");
            }
        }
    }

    #[test]
    fn crossing_streets_never_share_a_green() {
        let r = roads();
        let n = [8, 4];
        let mut green = [0; 4];
        for k in 0..6000 {
            let t = f64::from(k) * 0.1;
            let l: Vec<Light> = (0..4).map(|d| r.light(n, d, t)).collect();
            assert!(l[0] == Light::Red || l[1] == Light::Red);
            assert_eq!((l[0], l[1]), (l[2], l[3]));
            for (g, l) in green.iter_mut().zip(&l) {
                *g += usize::from(*l == Light::Green);
            }
        }
        assert!(green.iter().all(|&g| g > 1000));
    }
}
