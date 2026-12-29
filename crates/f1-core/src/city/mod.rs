//! 해온시: 시가지 서킷과 자유 주행이 함께 쓰는 도시 (`docs/CITY.md`).
//!
//! 난수는 고정 씨앗이고 삼각함수는 [`crate::jsmath`]라서 온라인의 모든 컴퓨터에서
//! 같은 도시가 나온다.

pub mod crowd;
pub mod furniture;
pub mod grid;
pub mod kerb;
pub mod lots;
pub mod outer;
pub mod plan;
pub mod plots;
pub mod roads;
mod solid;
pub mod street;
pub mod strip;
pub mod tower;
pub mod traffic;
pub mod venue;

use std::sync::{Arc, OnceLock};

use crate::jsmath::{cos, hypot, sin, smooth};
use crate::track::{surf, Loc};
use grid::{Grid, Rect};
pub use lots::{Building, Style};
pub use plan::Zone;
use plan::{COLS, PROMENADE, ROWS, SHORE};
use strip::{On, Strip, StripKind};
use venue::{Pad, Pane, Venue, VenueKind};

/// 보도 높이.
pub const CURB: f64 = 0.14;
/// 바다 높이.
pub const SEA: f64 = 0.0;
/// 고가 밑을 지나갈 수 없어 옆을 막는 높이.
pub const LOW: f64 = 4.6;
/// 바퀴가 올라설 수 있는 턱.
const STEP_UP: f64 = 0.9;

/// 격자 좌표를 월드 `(x, z)`로.
pub fn warp(u: f64, v: f64) -> [f64; 2] {
    [
        u + 42.0 * sin(v / 430.0 + 0.5) + 22.0 * sin(u / 610.0),
        v + 48.0 * sin(u / 650.0 + 0.3) + 16.0 * sin(v / 480.0),
    ]
}

/// 월드 좌표를 격자 좌표로.
pub fn unwarp(x: f64, z: f64) -> [f64; 2] {
    let (mut u, mut v) = (x, z);
    for _ in 0..5 {
        u = x - 42.0 * sin(v / 430.0 + 0.5) - 22.0 * sin(u / 610.0);
        v = z - 48.0 * sin(u / 650.0 + 0.3) - 16.0 * sin(v / 480.0);
    }
    [u, v]
}

/// 격자 좌표의 `u` 방향이 월드에서 가리키는 각도 (`atan2(dz, dx)`).
pub fn heading(u: f64, v: f64) -> f64 {
    let (a, b) = (warp(u - 1.0, v), warp(u + 1.0, v));
    crate::jsmath::atan2(b[1] - a[1], b[0] - a[0])
}

/// 수로에 잠긴 정도 (0..1).
fn channel(x: f64, z: f64) -> f64 {
    let [u, v] = unwarp(x, z);
    let [c, half, end] = outer::CHANNEL;
    let q = hypot((u - c) / half, ((end + half - v) / half).max(0.0));
    1.0 - smooth(0.8, 1.0, q)
}

/// 땅 높이와 기울기 `(h, dh/dx, dh/dz)`. `v`는 이 자리의 격자 좌표.
pub fn land(x: f64, z: f64, v: f64) -> [f64; 3] {
    // 바다에서 내륙으로 완만하게 오른다
    let (zc, flat) = if z < NORTH {
        // 북쪽 들판은 평평해진다
        let t = NORTH - z;
        let k = 1.0 + t / 150.0;
        (NORTH - t / k, 1.0 / (k * k))
    } else {
        (z, 1.0)
    };
    let q = (430.0 - zc) * 0.5;
    let r = hypot(q, 60.0);
    let (a, b) = (0.012, 5.0);
    let mut h = 3.2 + a * (q + r) + b * sin(x / 460.0 + 1.0) * smooth(300.0, -700.0, z);
    let mut hx = b / 460.0 * cos(x / 460.0 + 1.0) * smooth(300.0, -700.0, z);
    let mut hz = a * (-0.5 - 0.5 * q / r) * flat;
    if x > 1480.0 && x < 1760.0 && v > -260.0 {
        // 북항 수로
        let q = channel(x, z);
        if q > 0.0 {
            let e = 0.5;
            let (qx, qz) = ((channel(x + e, z) - q) / e, (channel(x, z + e) - q) / e);
            let bed = -3.4;
            hx = hx * (1.0 - q) + (bed - h) * qx;
            hz = hz * (1.0 - q) + (bed - h) * qz;
            h += (bed - h) * q;
        }
    }
    if v > PROMENADE {
        // 백사장
        let t = smooth(PROMENADE, SHORE + 40.0, v);
        h += (-3.5 - h) * t;
        let w = (SHORE + 40.0) - PROMENADE;
        let f = ((v - PROMENADE) / w).clamp(0.0, 1.0);
        hz -= 7.0 * 6.0 * f * (1.0 - f) / w;
    }
    [h, hx, hz]
}

/// 이보다 북쪽은 더 높아지지 않는다.
const NORTH: f64 = -1480.0;

/// 땅에 놓인 바깥 길과 그 땅의 높이 차이는 이보다 작다.
pub const ON_GRADE: f64 = 0.4;

/// 블록: 연석 안쪽의 `(u, v)` 사각형.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    pub u0: f64,
    pub v0: f64,
    pub u1: f64,
    pub v1: f64,
    pub zone: Zone,
    /// 보도 폭.
    pub walk: f64,
}

/// 모서리 반지름.
pub const CORNER: f64 = 8.0;

impl Block {
    /// 연석까지의 거리. 안쪽이 +.
    pub fn inside(&self, u: f64, v: f64) -> f64 {
        let qx = (self.u0 - u).max(u - self.u1) + CORNER;
        let qy = (self.v0 - v).max(v - self.v1) + CORNER;
        let out = if qx > 0.0 && qy > 0.0 {
            hypot(qx, qy)
        } else {
            qx.max(qy)
        };
        CORNER - out
    }
}

/// 벽 선분.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wall {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub y0: f64,
    pub y1: f64,
}

/// 기둥.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Post {
    pub p: [f64; 2],
    pub r: f64,
    pub y0: f64,
    pub y1: f64,
}

/// 어디를 딛고 있는지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Road,
    /// 블록 번호.
    Block(usize),
    /// 층 도로 번호.
    Strip(usize),
    Beach,
    /// 도시 바깥 들판.
    Outside,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ground {
    pub h: f64,
    /// 기울기 `(dh/dx, dh/dz)`.
    pub dx: f64,
    pub dz: f64,
    pub surf: u8,
    /// 차도 가장자리 바깥 거리. 차도 안은 음수.
    pub e: f64,
    pub spot: Spot,
}

#[derive(Debug, Clone)]
pub struct City {
    pub blocks: Vec<Block>,
    /// 칸마다 블록 번호 (`COLS - 1` x `ROWS`; 마지막 줄은 해안 산책로).
    cells: Vec<u16>,
    pub strips: Vec<Strip>,
    /// 도심 바깥 길의 차로. 자유 주행에만 있다.
    pub outer: outer::Outer,
    /// 도시 둘레의 서킷. 자유 주행에만 있다.
    pub circuits: Vec<plots::Placed>,
    /// 거리의 살림. 자유 주행에만 있다.
    pub furniture: Vec<furniture::Item>,
    /// 치이면 날아가는 가벼운 것만.
    light_grid: Grid,
    /// `(층 도로, 조각)`.
    segs: Vec<(u16, u32)>,
    seg_grid: Grid,
    pub buildings: Vec<Building>,
    pub walls: Vec<Wall>,
    wall_grid: Grid,
    pub posts: Vec<Post>,
    post_grid: Grid,
    /// 자유 주행의 도시.
    pub open: bool,
    /// 들어갈 수 있는 건물과 그 유리, 세워 둔 차. 시가지 서킷의 도시에는 없다.
    pub venues: Vec<Venue>,
    pub panes: Vec<Pane>,
    pub pads: Vec<Pad>,
}

/// 한 번만 만들어 함께 쓴다.
pub fn city() -> Arc<City> {
    static CITY: OnceLock<Arc<City>> = OnceLock::new();
    CITY.get_or_init(|| Arc::new(City::new(false))).clone()
}

/// 자유 주행의 도시. 관중석 자리에 건물이 서고, 들어갈 수 있는 건물이 있다.
pub fn open() -> Arc<City> {
    static CITY: OnceLock<Arc<City>> = OnceLock::new();
    CITY.get_or_init(|| Arc::new(City::new(true))).clone()
}

fn seg_rect(a: [f64; 2], b: [f64; 2], pad: f64) -> Rect {
    [
        a[0].min(b[0]) - pad,
        a[1].min(b[1]) - pad,
        a[0].max(b[0]) + pad,
        a[1].max(b[1]) + pad,
    ]
}

/// 두 점을 잇는 매끄러운 높이 변화: 가운데는 곧고 끝만 둥글다.
fn ramp(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    let k = 0.2;
    let y = if t < k {
        t * t / (2.0 * k)
    } else if t > 1.0 - k {
        (1.0 - k) - (1.0 - t) * (1.0 - t) / (2.0 * k)
    } else {
        t - k * 0.5
    };
    y / (1.0 - k)
}

impl City {
    fn new(open: bool) -> City {
        let (blocks, cells) = blocks();
        let mut c = City {
            blocks,
            cells,
            strips: vec![skyway(), tunnel()],
            outer: outer::Outer::default(),
            circuits: Vec::new(),
            furniture: Vec::new(),
            light_grid: Grid::default(),
            segs: Vec::new(),
            seg_grid: Grid::default(),
            buildings: Vec::new(),
            walls: Vec::new(),
            wall_grid: Grid::default(),
            posts: Vec::new(),
            post_grid: Grid::default(),
            open,
            venues: if open && venue::READY {
                venue::venues()
            } else {
                Vec::new()
            },
            panes: Vec::new(),
            pads: Vec::new(),
        };
        if open {
            c.circuits = plots::place();
            let (strips, outer) = outer::build(c.strips.len(), &c.circuits);
            c.strips.extend(strips);
            c.outer = outer;
        }
        c.index_strips();
        c.open_walls();
        c.buildings = lots::fill(&c);
        for (i, v) in c.venues.iter().enumerate() {
            let (walls, posts) = v.solids();
            c.walls.extend(walls);
            c.posts.extend(posts);
            c.panes.extend(v.panes(i));
            c.pads.extend(v.pads(i));
        }
        c.strip_walls();
        for q in &c.circuits {
            q.walls(&mut c.walls);
        }
        for b in &c.buildings {
            let k = b.k;
            for i in 0..4 {
                c.walls.push(Wall {
                    a: k[i],
                    b: k[(i + 1) % 4],
                    y0: b.y - 4.0,
                    y1: b.y + b.h,
                });
                // 차 옆구리가 걸리는 모서리
                c.posts.push(Post {
                    p: k[i],
                    r: 0.12,
                    y0: b.y - 4.0,
                    y1: b.y + b.h,
                });
            }
        }
        if open {
            let stops = kerb::Kerb::new(&c).stops;
            c.furniture = furniture::place(&c, &stops);
            let (mut walls, mut posts) = (Vec::new(), Vec::new());
            for q in &c.furniture {
                q.solids(&mut walls, &mut posts);
            }
            furniture::landmarks(&c, &mut posts);
            c.walls.extend(walls);
            c.posts.extend(posts);
            let light = |q: &furniture::Item| {
                let r = if q.kind.light() {
                    4.0
                } else {
                    f64::NEG_INFINITY
                };
                let p = [q.p[0], q.p[2]];
                seg_rect(p, p, r)
            };
            c.light_grid = Grid::new(16.0, &c.furniture.iter().map(light).collect::<Vec<_>>());
        }
        c.wall_grid = Grid::new(
            16.0,
            &c.walls
                .iter()
                .map(|w| seg_rect(w.a, w.b, 4.0))
                .collect::<Vec<_>>(),
        );
        c.post_grid = Grid::new(
            16.0,
            &c.posts
                .iter()
                .map(|p| seg_rect(p.p, p.p, p.r + 4.0))
                .collect::<Vec<_>>(),
        );
        c
    }

    fn index_strips(&mut self) {
        let mut boxes = Vec::new();
        self.segs.clear();
        for (i, s) in self.strips.iter().enumerate() {
            for k in 0..s.len() - 1 {
                let (a, b) = (s.p[k], s.p[k + 1]);
                self.segs.push((i as u16, k as u32));
                boxes.push(seg_rect([a[0], a[2]], [b[0], b[2]], s.half + 1.0));
            }
        }
        self.seg_grid = Grid::new(32.0, &boxes);
    }

    /// 땅이나 다른 길과 높이가 이어지는 곳의 벽을 연다.
    fn open_walls(&mut self) {
        for i in 0..self.strips.len() {
            for k in 0..self.strips[i].len() {
                for (side, sg) in [1.0, -1.0].into_iter().enumerate() {
                    let s = &self.strips[i];
                    let p = s.side(k, sg * (s.half + 0.3));
                    let [_, v] = unwarp(p[0], p[2]);
                    let land = land(p[0], p[2], v)[0];
                    let level = s.kind == StripKind::Rural || (land - p[1]).abs() < 0.25;
                    let joined = self
                        .strips_at(p[0], p[2], 0.0)
                        .any(|(j, on)| j != i && (on.h - p[1]).abs() < 0.6);
                    if level || joined {
                        self.strips[i].wall[side][k] = false;
                    }
                }
            }
        }
    }

    /// 난간, 옹벽, 기둥.
    fn strip_walls(&mut self) {
        for s in &self.strips {
            for k in 0..s.len() - 1 {
                for (side, sg) in [1.0, -1.0].into_iter().enumerate() {
                    if !(s.wall[side][k] && s.wall[side][k + 1]) {
                        continue;
                    }
                    let (a, b) = (s.side(k, sg * s.half), s.side(k + 1, sg * s.half));
                    let ground = land(a[0], a[2], unwarp(a[0], a[2])[1])[0];
                    let (y0, y1) = match s.kind {
                        // 낮은 램프는 땅에서부터 막힌다
                        StripKind::Deck => (
                            if a[1] - ground < LOW {
                                ground
                            } else {
                                a[1] - 1.3
                            },
                            a[1] + 1.0,
                        ),
                        _ => (
                            a[1],
                            if s.roof[k] {
                                ground - 0.6
                            } else {
                                ground + 1.0
                            },
                        ),
                    };
                    self.walls.push(Wall {
                        a: [a[0], a[2]],
                        b: [b[0], b[2]],
                        y0,
                        y1,
                    });
                }
            }
        }
        // 길을 가로지르는 벽: 지하차도 입구 위와, 낮아진 고가 밑
        for s in &self.strips {
            let above: Vec<f64> =
                s.p.iter()
                    .map(|p| p[1] - land(p[0], p[2], unwarp(p[0], p[2])[1])[0])
                    .collect();
            for k in 0..s.len() - 1 {
                let (i, y0, y1) = match s.kind {
                    StripKind::Cut if s.roof[k] != s.roof[k + 1] => {
                        let i = if s.roof[k] { k } else { k + 1 };
                        let g = s.p[i][1] - above[i];
                        (i, g - 0.7, g + 1.0)
                    }
                    StripKind::Deck if (above[k] < LOW) != (above[k + 1] < LOW) => {
                        let i = k + 1;
                        (i, s.p[i][1] - above[i] - 0.5, s.p[i][1] - 1.2)
                    }
                    _ => continue,
                };
                let (a, b) = (s.side(i, s.half), s.side(i, -s.half));
                self.walls.push(Wall {
                    a: [a[0], a[2]],
                    b: [b[0], b[2]],
                    y0,
                    y1,
                });
            }
        }
        for p in self.pillars() {
            let y = p[1];
            let ground = land(p[0], p[2], unwarp(p[0], p[2])[1])[0];
            self.posts.push(Post {
                p: [p[0], p[2]],
                r: 1.0,
                y0: ground - 1.0,
                y1: y,
            });
        }
    }

    /// 고가 기둥: `[x, 상판 높이, z, 진행 각도]`.
    pub fn pillars(&self) -> Vec<[f64; 4]> {
        let mut out = Vec::new();
        for s in self.strips.iter().filter(|s| s.kind == StripKind::Deck) {
            let mut next = 20.0;
            for k in 0..s.len() {
                if s.s[k] < next {
                    continue;
                }
                let p = s.p[k];
                let [u, v] = unwarp(p[0], p[2]);
                let ground = land(p[0], p[2], v)[0];
                if p[1] - ground < LOW + 1.0 || !self.pillar_fits(u, v) {
                    continue;
                }
                let on_road = self
                    .strips_at(p[0], p[2], 2.5)
                    .any(|(_, on)| on.h < p[1] - 2.0);
                if on_road {
                    continue;
                }
                next = s.s[k] + 32.0;
                let t = s.t[k];
                out.push([p[0], p[1], p[2], crate::jsmath::atan2(t[0], t[1])]);
            }
        }
        out
    }

    /// 교차로 한가운데와 시가지 서킷을 막지 않는 자리인지.
    fn pillar_fits(&self, u: f64, v: f64) -> bool {
        let near = |lines: &[plan::Line], at: f64, pad: f64| {
            lines.iter().any(|l| (l.at - at).abs() < l.half + pad)
        };
        !(near(&COLS, u, 2.5) && near(&ROWS, v, 2.5)) && !(v > 340.0 && v < 374.0)
    }

    /// `(x, z)`를 덮는 층 도로들.
    pub fn strips_at(&self, x: f64, z: f64, pad: f64) -> impl Iterator<Item = (usize, On)> + '_ {
        self.seg_grid.at(x, z).iter().filter_map(move |&i| {
            let (s, k) = self.segs[i as usize];
            let on = self.strips[s as usize].on(k as usize, x, z, pad)?;
            Some((s as usize, on))
        })
    }

    /// 블록 번호. 격자 바깥이면 없다.
    pub fn block_at(&self, u: f64, v: f64) -> Option<usize> {
        let last = COLS.len() - 1;
        if u < COLS[0].at || u >= COLS[last].at || v < ROWS[0].at || v >= PROMENADE {
            return None;
        }
        let i = COLS.partition_point(|l| l.at <= u) - 1;
        let j = ROWS.partition_point(|l| l.at <= v) - 1;
        Some(usize::from(self.cells[j * last + i]))
    }

    /// 층 도로를 뺀 땅.
    pub fn street_level(&self, x: f64, z: f64) -> Ground {
        self.level_at(x, z, 1e4)
    }

    fn level_at(&self, x: f64, z: f64, y: f64) -> Ground {
        if let Some(g) = self.circuits.iter().find_map(|c| c.level(x, z, y)) {
            return g;
        }
        let [u, v] = unwarp(x, z);
        let [mut h, dx, dz] = land(x, z, v);
        let (surf, e, spot);
        if let Some(b) = self.block_at(u, v) {
            let q = self.blocks[b].inside(u, v);
            if q <= 0.0 {
                (surf, e, spot) = (surf::ROAD, q, Spot::Road);
            } else {
                h += CURB * smooth(0.0, 0.25, q);
                let zone = self.blocks[b].zone;
                surf = if q > self.blocks[b].walk && zone == Zone::Park {
                    surf::GRASS
                } else {
                    surf::RUNOFF
                };
                (e, spot) = (q, Spot::Block(b));
            }
        } else {
            let last = COLS.len() - 1;
            let out = (COLS[0].at - COLS[0].half - u)
                .max(u - COLS[last].at - COLS[last].half)
                .max(ROWS[0].at - ROWS[0].half - v);
            if v >= PROMENADE {
                (surf, e, spot) = (surf::SAND, v - PROMENADE, Spot::Beach);
            } else if out <= 0.0 {
                (surf, e, spot) = (surf::ROAD, out, Spot::Road);
            } else {
                (surf, e, spot) = (surf::GRASS, out, Spot::Outside);
            }
        }
        Ground {
            h,
            dx,
            dz,
            surf,
            e,
            spot,
        }
    }

    /// 높이 `y`에서 딛는 곳.
    pub fn ground(&self, x: f64, z: f64, y: f64) -> Ground {
        let mut low: Option<Ground> = None;
        let mut best: Option<Ground> = None;
        let mut open = false;
        let mut level = f64::INFINITY;
        let mut take = |g: Ground| {
            if g.h <= y + STEP_UP && best.is_none_or(|b| g.h > b.h) {
                best = Some(g);
            }
            if low.is_none_or(|b| g.h < b.h) {
                low = Some(g);
            }
        };
        for (i, on) in self.strips_at(x, z, 0.0) {
            let s = &self.strips[i];
            open |= s.kind == StripKind::Cut && !s.roof[on.seg];
            let e = on.d.abs() - s.half;
            if i >= 2 {
                level = on.h;
            }
            take(Ground {
                h: on.h,
                dx: on.slope * on.t[0],
                dz: on.slope * on.t[1],
                surf: surf::ROAD,
                e,
                spot: Spot::Strip(i),
            });
        }
        if !open {
            let mut g = self.level_at(x, z, y);
            for v in &self.venues {
                if let Some([h, dx, dz]) = v.level(x, z, g.h) {
                    (g.h, g.dx, g.dz, g.surf) = (h, dx, dz, surf::ROAD);
                }
            }
            // 들판에 놓인 길은 옆으로 기운 땅에 묻히지 않는다
            if (g.h - level).abs() > ON_GRADE {
                take(g);
            }
            if let Some(h) = self.deck(x, z) {
                take(Ground {
                    h,
                    dx: 0.0,
                    dz: 0.0,
                    surf: surf::ROAD,
                    ..g
                });
            }
        }
        best.or(low).expect("ground or a strip")
    }

    /// [`Loc`]의 높이, 노면, 법선을 이 자리의 것으로 채운다.
    pub fn fill(&self, x: f64, z: f64, y: f64, o: &mut Loc) -> Ground {
        let g = self.ground(x, z, y);
        o.h = g.h;
        o.surf = g.surf;
        o.e = g.e;
        o.sl = g.dx * o.ax + g.dz * o.az;
        o.sd = g.dx * o.az - g.dz * o.ax;
        let l = 1.0 / (g.dx * g.dx + 1.0 + g.dz * g.dz).sqrt();
        o.nx = -g.dx * l;
        o.ny = l;
        o.nz = -g.dz * l;
        g
    }

    pub fn venue(&self, kind: VenueKind) -> Option<&Venue> {
        self.venues.iter().find(|v| v.kind == kind)
    }

    /// 이 자리를 덮는 건물.
    pub fn venue_at(&self, x: f64, z: f64, y: f64) -> Option<&Venue> {
        self.venues
            .iter()
            .find(|v| v.inside(x, z, 0.0) && y > v.floor - 1.0 && y < v.floor + v.h)
    }

    pub fn walls_at(&self, x: f64, z: f64) -> impl Iterator<Item = &Wall> {
        self.wall_grid
            .at(x, z)
            .iter()
            .map(|&i| &self.walls[i as usize])
    }

    /// 이 자리 둘레의 가벼운 물건의 번호.
    pub fn light_at(&self, x: f64, z: f64) -> &[u32] {
        self.light_grid.at(x, z)
    }

    pub fn posts_at(&self, x: f64, z: f64) -> impl Iterator<Item = &Post> {
        self.post_grid
            .at(x, z)
            .iter()
            .map(|&i| &self.posts[i as usize])
    }
}

fn blocks() -> (Vec<Block>, Vec<u16>) {
    let (cols, rows) = (COLS.len() - 1, ROWS.len() - 1);
    let mut blocks = Vec::new();
    let mut cells = vec![u16::MAX; cols * ROWS.len()];
    let mut add = |[i0, i1, j0, j1]: [usize; 4], zone: Zone, cells: &mut Vec<u16>| {
        for j in j0..j1 {
            for i in i0..i1 {
                cells[j * cols + i] = blocks.len() as u16;
            }
        }
        blocks.push(Block {
            u0: COLS[i0].at + COLS[i0].half,
            u1: COLS[i1].at - COLS[i1].half,
            v0: ROWS[j0].at + ROWS[j0].half,
            v1: ROWS.get(j1).map_or(PROMENADE, |l| l.at - l.half),
            zone,
            walk: match zone {
                Zone::Tower | Zone::Shops | Zone::Plaza => 4.5,
                Zone::Waterfront => 5.5,
                _ => 3.2,
            },
        });
    };
    for m in &plan::MERGES {
        add(m.cells, m.zone, &mut cells);
    }
    for j in 0..rows {
        for i in 0..cols {
            if cells[j * cols + i] == u16::MAX {
                add([i, i + 1, j, j + 1], plan::zone(i, j), &mut cells);
            }
        }
    }
    add([0, cols, rows, rows + 1], Zone::Waterfront, &mut cells);
    let w = blocks.last_mut().expect("waterfront");
    // 해안은 격자 끝까지 이어진다
    w.v1 = PROMENADE + CORNER;
    (blocks, cells)
}

fn world_path(p: &[[f64; 4]]) -> Vec<[f64; 4]> {
    // 간격이 고르도록 다시 나눈다
    let dense: Vec<[f64; 4]> = plan::round_path(p, false, 1.0)
        .iter()
        .map(|q| {
            let w = warp(q[0], q[1]);
            [w[0], w[1], q[0], q[1]]
        })
        .collect();
    let mut s = vec![0.0];
    for i in 1..dense.len() {
        s.push(s[i - 1] + hypot(dense[i][0] - dense[i - 1][0], dense[i][1] - dense[i - 1][1]));
    }
    let total = s[s.len() - 1];
    let n = (total / 4.0).round() as usize;
    let mut k = 0;
    (0..=n)
        .map(|i| {
            let at = total * i as f64 / n as f64;
            while k + 2 < s.len() && s[k + 1] < at {
                k += 1;
            }
            let f = ((at - s[k]) / (s[k + 1] - s[k])).clamp(0.0, 1.0);
            std::array::from_fn(|c| dense[k][c] + (dense[k + 1][c] - dense[k][c]) * f)
        })
        .collect()
}

fn skyway() -> Strip {
    let path: Vec<[f64; 4]> = plan::SKYWAY
        .iter()
        .map(|c| [c[0], c[1], c[2], 0.0])
        .collect();
    let pts = world_path(&path);
    let mut s = vec![0.0];
    for i in 1..pts.len() {
        s.push(s[i - 1] + hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]));
    }
    let total = s[s.len() - 1];
    let p = pts
        .iter()
        .zip(&s)
        .map(|(q, &s)| {
            let up = ramp(6.0, 225.0, s) * ramp(6.0, 250.0, total - s);
            let ground = land(q[0], q[1], q[3])[0];
            [q[0], ground + plan::SKYWAY_H * up, q[1]]
        })
        .collect();
    Strip::new("해안 고가도로", StripKind::Deck, plan::SKYWAY_HALF, p)
}

fn tunnel() -> Strip {
    let path = plan::TUNNEL.map(|c| [c[0], c[1], c[2], 0.0]);
    let pts = world_path(&path);
    let [r0, r1] = plan::TUNNEL_ROOF;
    let (u0, u1) = (plan::TUNNEL[0][0], plan::TUNNEL[1][0]);
    let p = pts
        .iter()
        .map(|q| {
            let down = ramp(u0 + 2.0, r0 + 6.0, q[2]) * (1.0 - ramp(r1 - 6.0, u1 - 2.0, q[2]));
            let ground = land(q[0], q[1], q[3])[0];
            [q[0], ground - plan::TUNNEL_D * down, q[1]]
        })
        .collect();
    let mut s = Strip::new("시청 지하차도", StripKind::Cut, plan::TUNNEL_HALF, p);
    s.roof = pts.iter().map(|q| q[2] > r0 && q[2] < r1).collect();
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warp_inverts() {
        for (u, v) in [
            (-1500.0, -1000.0),
            (0.0, 0.0),
            (840.0, 430.0),
            (1500.0, 600.0),
        ] {
            let [x, z] = warp(u, v);
            let [a, b] = unwarp(x, z);
            assert!(
                (a - u).abs() < 0.01 && (b - v).abs() < 0.01,
                "{u} {v}: {a} {b}"
            );
        }
    }

    #[test]
    fn levels_at_crossings() {
        let c = city();
        // 고가 밑과 위
        let [x, z] = warp(840.0, 80.0);
        let low = c.ground(x, z, 0.0);
        let g = low.h;
        assert_eq!(low.spot, Spot::Road);
        let high = c.ground(x, z, g + 10.0);
        assert_eq!(high.spot, Spot::Strip(0));
        assert!((high.h - g - plan::SKYWAY_H).abs() < 0.05);
        // 위에서 조금 떠도 상판이다
        assert_eq!(c.ground(x, z, g + 25.0).spot, Spot::Strip(0));
        // 지하차도: 지붕 있는 교차로
        let [x, z] = warp(-300.0, -60.0);
        let top = c.ground(x, z, c.street_level(x, z).h);
        assert_eq!(top.spot, Spot::Road);
        assert_eq!(c.ground(x, z, top.h - 6.0).spot, Spot::Strip(1));
        // 지붕 없는 구간에는 땅이 없다
        let [x, z] = warp(-400.0, -60.0);
        assert_eq!(c.ground(x, z, 50.0).spot, Spot::Strip(1));
    }

    #[test]
    fn strips_join_the_street() {
        let c = city();
        for s in &c.strips {
            for k in [0, s.len() - 1] {
                let p = s.p[k];
                assert!(
                    (c.street_level(p[0], p[2]).h - p[1]).abs() < 0.02,
                    "{}",
                    s.name
                );
            }
            let steep = s.slope.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
            assert!(steep < 0.1, "{} {steep}", s.name);
        }
    }

    #[test]
    fn buildings_stay_off_the_roads() {
        let c = city();
        assert!(c.buildings.len() > 800, "{}", c.buildings.len());
        for b in &c.buildings {
            for p in b.k {
                let g = c.street_level(p[0], p[1]);
                assert!(matches!(g.spot, Spot::Block(_)), "{b:?}");
                assert_eq!(c.strips_at(p[0], p[1], 1.0).count(), 0, "{b:?}");
            }
        }
    }
}
