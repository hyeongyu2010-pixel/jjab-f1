//! 도시 둘레에 놓은 기존 서킷들.
//!
//! 서킷을 하나 더 놓으려면 [`PLOTS`]에 한 줄을 더한다. 서킷은 평행 이동만 하고, 둘레의
//! 땅은 도시의 땅으로 이어진다. 방호벽 한 곳을 열고 진입로를 잇는다.

use std::sync::Arc;

use super::grid::Grid;
use super::outer::even;
use super::{land, unwarp, Ground, Spot, Wall};
use crate::circuits::circuit;
use crate::jsmath::smooth;
use crate::terrain::Terrain;
use crate::track::{Gate, Loc, Track};
use crate::track_data::all_raw;

pub struct Plot {
    pub id: &'static str,
    /// 서킷 원점이 놓이는 월드 좌표.
    pub at: [f64; 2],
    /// 방호벽을 여는 곳: 서킷 좌표의 가까운 점과 쪽 (+1 왼쪽).
    pub gate: [f64; 2],
    pub side: f64,
    /// 진입로가 시작해서 지나는 점 (월드 좌표). 다른 길 위에서 시작한다.
    pub road: &'static [[f64; 2]],
}

pub const PLOTS: [Plot; 13] = [
    Plot {
        id: "monza",
        at: [100.0, -2800.0],
        gate: [-385.0, 934.0],
        side: 1.0,
        road: &[
            [-6.0, -1392.0],
            [-10.0, -1510.0],
            [-70.0, -1720.0],
            [-155.0, -1835.0],
        ],
    },
    // 몬차 길에서 서쪽으로
    Plot {
        id: "hungaroring",
        at: [-3450.0, -2400.0],
        gate: [-163.0, 388.0],
        side: 1.0,
        road: &[
            [-9.0, -1500.0],
            [-150.0, -1494.0],
            [-821.0, -1502.0],
            [-1700.0, -1512.0],
            [-2600.0, -1500.0],
            [-3300.0, -1500.0],
            [-3600.0, -1560.0],
            [-3725.0, -1740.0],
            [-3652.0, -1960.0],
        ],
    },
    Plot {
        id: "spa",
        at: [-1750.0, -2850.0],
        gate: [-550.0, 885.0],
        side: 1.0,
        road: &[
            [-2180.0, -1506.0],
            [-2300.0, -1580.0],
            [-2375.0, -1740.0],
            [-2336.0, -1917.0],
        ],
    },
    Plot {
        id: "canyon",
        at: [-1618.0, -4391.0],
        gate: [-290.0, 0.0],
        side: -1.0,
        road: &[
            [-821.0, -1502.0],
            [-826.0, -1700.0],
            [-815.0, -2600.0],
            [-822.0, -3700.0],
            [-870.0, -4040.0],
            [-1090.0, -4148.0],
            [-1680.0, -4150.0],
            [-1880.0, -4210.0],
            [-1908.0, -4331.0],
        ],
    },
    // 몬차 길에서 동쪽으로
    Plot {
        id: "barcelona",
        at: [3360.0, -2450.0],
        gate: [-430.0, 295.0],
        side: 1.0,
        road: &[
            [-9.0, -1500.0],
            [150.0, -1494.0],
            [1023.0, -1502.0],
            [1800.0, -1512.0],
            [2380.0, -1512.0],
            [2640.0, -1575.0],
            [2745.0, -1740.0],
            [2745.0, -1980.0],
            [2752.0, -2150.0],
            [2805.0, -2222.0],
            [2882.0, -2185.0],
        ],
    },
    Plot {
        id: "silverstone",
        at: [1830.0, -2700.0],
        gate: [-265.0, 628.0],
        side: 1.0,
        road: &[
            [1370.0, -1507.0],
            [1420.0, -1640.0],
            [1450.0, -1860.0],
            [1523.0, -2030.0],
        ],
    },
    Plot {
        id: "redbullring",
        at: [0.0, -4805.0],
        gate: [212.0, 312.0],
        side: 1.0,
        road: &[
            [1023.0, -1502.0],
            [1020.0, -1700.0],
            [1030.0, -2600.0],
            [1018.0, -3700.0],
            [950.0, -4040.0],
            [700.0, -4190.0],
            [400.0, -4260.0],
            [255.0, -4340.0],
            [230.0, -4433.0],
        ],
    },
    Plot {
        id: "forest",
        at: [1590.0, -4094.0],
        gate: [-298.0, 2.0],
        side: -1.0,
        road: &[
            [1020.0, -3600.0],
            [1070.0, -3790.0],
            [1210.0, -3890.0],
            [1285.0, -3950.0],
            [1298.0, -4032.0],
        ],
    },
    // 굽은 해안도로에서
    Plot {
        id: "suzuka",
        at: [-3550.0, -700.0],
        gate: [939.0, 312.0],
        side: 1.0,
        road: &[
            [-2160.0, -205.0],
            [-2270.0, -235.0],
            [-2400.0, -340.0],
            [-2490.0, -450.0],
            [-2563.0, -430.0],
        ],
    },
    Plot {
        id: "cota",
        at: [3500.0, -760.0],
        gate: [-793.0, -18.0],
        side: -1.0,
        road: &[
            [2163.0, -229.0],
            [2290.0, -290.0],
            [2430.0, -520.0],
            [2480.0, -780.0],
            [2560.0, -930.0],
            [2650.0, -920.0],
            [2683.0, -832.0],
        ],
    },
    // 헝가로링과 스파 사이로
    Plot {
        id: "zandvoort",
        at: [-3400.0, -4250.0],
        gate: [437.0, 100.0],
        side: 1.0,
        road: &[
            [-2600.0, -1500.0],
            [-2648.0, -1700.0],
            [-2640.0, -2600.0],
            [-2650.0, -3500.0],
            [-2690.0, -3820.0],
            [-2780.0, -3990.0],
            [-2880.0, -4085.0],
        ],
    },
    // 실버스톤과 바르셀로나 사이로
    Plot {
        id: "interlagos",
        at: [3350.0, -4200.0],
        gate: [228.0, 212.0],
        side: -1.0,
        road: &[
            [2745.0, -1740.0],
            [2690.0, -1930.0],
            [2612.0, -2200.0],
            [2606.0, -2700.0],
            [2612.0, -3150.0],
            [2760.0, -3350.0],
            [3300.0, -3362.0],
            [3680.0, -3400.0],
            [3800.0, -3560.0],
            [3790.0, -3790.0],
            [3690.0, -3945.0],
        ],
    },
    // 바르셀로나와 오스틴 사이로
    Plot {
        id: "montreal",
        at: [4695.0, -2760.0],
        gate: [-168.0, 441.0],
        side: 1.0,
        road: &[
            [2640.0, -1575.0],
            [2800.0, -1588.0],
            [3400.0, -1580.0],
            [4000.0, -1578.0],
            [4270.0, -1630.0],
            [4380.0, -1830.0],
            [4390.0, -2120.0],
            [4425.0, -2290.0],
        ],
    },
];

/// 서킷 끝에서 구역의 경계까지.
const MARGIN: f64 = 260.0;
/// 도시의 땅으로 이어지는 폭: 방호벽에서 잰 거리.
const BLEND: [f64; 2] = [22.0, 165.0];
const HINT: f64 = 40.0;
/// 방호벽에서 이보다 멀면 코너 안쪽이 아니다.
const TIGHT: f64 = 30.0;
const NONE: u32 = u32::MAX;
/// 서킷의 가장 낮은 노면은 이 높이보다 낮아지지 않는다.
const LOWEST: f64 = 2.5;
/// 여는 방호벽의 반 길이.
const OPEN: f64 = 13.0;
pub const ROAD_HALF: f64 = 5.4;

#[derive(Debug, Clone)]
pub struct Placed {
    pub track: Arc<Track>,
    pub terrain: Arc<Terrain>,
    /// `[x0, z0, x1, z1]`
    pub rect: [f64; 4],
    /// 진입로. 서킷의 노면에서 끝난다.
    pub road: Vec<[f64; 3]>,
    /// 칸마다 가까운 구간들의 샘플. 빈 자리는 `NONE`.
    hints: Vec<[u32; 3]>,
    cols: usize,
}

fn away(x: f64, z: f64) -> f64 {
    (x * x + z * z).sqrt()
}

/// 도시의 땅 높이.
fn field(x: f64, z: f64) -> f64 {
    land(x, z, unwarp(x, z)[1])[0]
}

pub(super) fn place() -> Vec<Placed> {
    let raw = all_raw();
    let one = |p: &'static Plot| {
        let raw = raw.iter().find(|r| r.id == p.id).expect("circuit data");
        let meta = circuit(p.id).expect("circuit");
        Placed::new(p, Track::new(raw, meta))
    };
    // A browser has no threads.
    #[cfg(target_family = "wasm")]
    let mut all: Vec<Placed> = PLOTS.iter().map(one).collect();
    #[cfg(not(target_family = "wasm"))]
    let mut all: Vec<Placed> = std::thread::scope(|s| {
        let jobs: Vec<_> = PLOTS.iter().map(|p| s.spawn(move || one(p))).collect();
        jobs.into_iter()
            .map(|j| j.join().expect("placed circuit"))
            .collect()
    });
    // 길이 남의 구역 가장자리도 지난다
    let roads: Vec<[f64; 3]> = all.iter().flat_map(|c| c.road.iter().copied()).collect();
    #[cfg(target_family = "wasm")]
    for c in &mut all {
        c.bed(&roads);
    }
    #[cfg(not(target_family = "wasm"))]
    std::thread::scope(|s| {
        for c in &mut all {
            s.spawn(|| c.bed(&roads));
        }
    });
    all
}

/// 샘플 `(번호, 제곱 거리)`에서 서로 떨어진 가까운 구간을 셋까지 고른다.
fn sections(d: &[f64], step: usize) -> [u32; 3] {
    let n = d.len();
    let mut low: Vec<usize> = (0..n)
        .filter(|&i| d[i] <= d[(i + n - 1) % n] && d[i] < d[(i + 1) % n])
        .collect();
    low.sort_by(|&a, &b| d[a].total_cmp(&d[b]));
    let reach = low.first().map_or(0.0, |&i| d[i].sqrt()) + 62.0;
    let mut out = [NONE; 3];
    for (o, &i) in out
        .iter_mut()
        .zip(low.iter().filter(|&&i| d[i].sqrt() < reach))
    {
        *o = (i * step) as u32;
    }
    out
}

impl Placed {
    fn new(p: &Plot, mut t: Track) -> Placed {
        let k = t.nearest_index(p.gate[0], p.gate[1]);
        let left = p.side > 0.0;
        let edge = |t: &Track, d: f64| {
            let (x, z) = (f64::from(t.px[k]), f64::from(t.pz[k]));
            let d = p.side * d;
            [x + f64::from(t.tz[k]) * d, z - f64::from(t.tx[k]) * d]
        };
        let b = f64::from(if left { t.bl[k] } else { t.br[k] });
        let [gx, gz] = edge(&t, b + 40.0);
        let low = t.py.iter().fold(f64::MAX, |m, &y| m.min(f64::from(y)));
        let up = (field(gx + p.at[0], gz + p.at[1]) - f64::from(t.py[k])).max(LOWEST - low);
        t.shift([p.at[0], up, p.at[1]]);
        t.gate = Some(Gate {
            left,
            at: k,
            half: (OPEN / t.ds).round() as usize,
        });
        let span = |a: &[f32]| {
            a.iter().fold((f64::MAX, f64::MIN), |q, &v| {
                (q.0.min(f64::from(v)), q.1.max(f64::from(v)))
            })
        };
        let ((x0, x1), (z0, z1)) = (span(&t.px), span(&t.pz));
        let rect = [x0 - MARGIN, z0 - MARGIN, x1 + MARGIN, z1 + MARGIN];

        // 진입로의 평면 모양
        let w = f64::from(if left { t.wl[k] } else { t.wr[k] });
        let mut pts = p.road.to_vec();
        pts.push(edge(&t, b + 14.0));
        pts.push(edge(&t, w - 0.4));
        let path = super::outer::curve(&pts);
        let path = even(&path);

        let mut g = Terrain::new(&t);
        let near: Vec<[f64; 3]> = (0..t.n)
            .step_by(6)
            .map(|i| {
                [
                    f64::from(t.px[i]),
                    f64::from(t.pz[i]),
                    f64::from(t.bl[i].max(t.br[i])),
                ]
            })
            .collect();
        g.settle(rect, |x, z, h| {
            let q = near
                .iter()
                .fold(1e9, |m: f64, s| m.min(away(s[0] - x, s[1] - z) - s[2]));
            let rim = (x - rect[0])
                .min(rect[2] - x)
                .min(z - rect[1])
                .min(rect[3] - z);
            let k = smooth(BLEND[0], BLEND[1], q).max(smooth(40.0, 12.0, rim));
            h + (field(x, z) - h) * k
        });
        let cols = ((rect[2] - rect[0]) / HINT) as usize + 1;
        let rows = ((rect[3] - rect[1]) / HINT) as usize + 1;
        const STEP: usize = 4;
        let hints = (0..cols * rows)
            .map(|c| {
                let x = rect[0] + ((c % cols) as f64 + 0.5) * HINT;
                let z = rect[1] + ((c / cols) as f64 + 0.5) * HINT;
                let d: Vec<f64> = (0..t.n / STEP)
                    .map(|i| {
                        let i = i * STEP;
                        let (dx, dz) = (f64::from(t.px[i]) - x, f64::from(t.pz[i]) - z);
                        dx * dx + dz * dz
                    })
                    .collect();
                sections(&d, STEP)
            })
            .collect();
        let mut out = Placed {
            track: Arc::new(t),
            terrain: Arc::new(g),
            rect,
            road: Vec::new(),
            hints,
            cols,
        };
        // 높이를 고르고, 길 밑의 땅은 조금 낮춘다
        let y: Vec<f64> = path
            .iter()
            .map(|q| {
                out.level(q[0], q[1], 1e4)
                    .map_or_else(|| field(q[0], q[1]), |g| g.h)
            })
            .collect();
        let last = y.len() - 1;
        out.road = (0..=last)
            .map(|i| {
                let r = 4.min(i).min(last - i);
                let h = y[i - r..=i + r].iter().sum::<f64>() / (2 * r + 1) as f64;
                [path[i][0], h, path[i][1]]
            })
            .collect();
        out
    }

    /// 길 밑의 땅은 조금 낮추고 나무를 치운다.
    fn bed(&mut self, roads: &[[f64; 3]]) {
        let road: Vec<[f64; 3]> = roads
            .iter()
            .copied()
            .filter(|p| self.depth(p[0], p[2]) > -30.0)
            .collect();
        // 길 둘레만 살핀다
        let reach = ROAD_HALF + 9.0;
        let boxes: Vec<_> = road
            .iter()
            .map(|p| [p[0] - reach, p[2] - reach, p[0] + reach, p[2] + reach])
            .collect();
        let grid = Grid::new(16.0, &boxes);
        let near = |x: f64, z: f64| grid.at(x, z).iter().map(|&i| &road[i as usize]);
        let rect = self.rect;
        let g = Arc::make_mut(&mut self.terrain);
        g.settle(rect, |x, z, h| {
            let d = near(x, z)
                .map(|p| (away(p[0] - x, p[2] - z), p[1]))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match d {
                Some((d, y)) if d < reach => h.min(y - 0.12),
                _ => h,
            }
        });
        g.clear_trees(|x, z| near(x, z).all(|p| away(p[0] - x, p[2] - z) > ROAD_HALF + 5.0));
    }

    /// 구역 안으로 들어온 거리. 밖이면 음수.
    pub fn depth(&self, x: f64, z: f64) -> f64 {
        let r = &self.rect;
        (x - r[0]).min(r[2] - x).min(z - r[1]).min(r[3] - z)
    }

    /// `(x, z)`의 서킷 좌표. 길이 겹치는 곳에서는 높이 `y`에 맞는 길을 고른다.
    pub fn locate(&self, x: f64, z: f64, y: f64) -> Loc {
        let (a, b) = (
            ((x - self.rect[0]) / HINT) as usize,
            ((z - self.rect[1]) / HINT) as usize,
        );
        let k = (b * self.cols + a.min(self.cols - 1)).min(self.hints.len() - 1);
        let t = &*self.track;
        let at = |i: u32| {
            let mut o = Loc::default();
            t.locate(x, z, i as usize, &mut o);
            o
        };
        let list = self.hints[k];
        // (방호벽 안이면 0, 높이로 매긴 차례)
        let rank = |o: &Loc| -> (f64, f64) {
            let b = if o.d > 0.0 { &t.bl } else { &t.br };
            let out = o.d.abs() - t.lerp(b, o.i, o.f);
            if out > 0.0 {
                return (1.0, out);
            }
            let mut q = *o;
            t.surface(&mut q);
            (0.0, if q.h < y + 1.2 { y - q.h } else { 1e4 + q.h })
        };
        let best = |list: &mut dyn Iterator<Item = u32>| {
            list.map(at)
                .map(|o| (rank(&o), o))
                .min_by(|a, b| a.0 .0.total_cmp(&b.0 .0).then(a.0 .1.total_cmp(&b.0 .1)))
        };
        let found = || list.into_iter().filter(|&i| i != NONE);
        let Some(first) = best(&mut found()) else {
            return at(0);
        };
        if first.0 .0 == 0.0 || first.0 .1 > TIGHT {
            return first.1;
        }
        // 급한 코너의 안쪽에서는 가까운 점이 여럿이라 앞뒤에서도 찾는다
        let n = t.n as u32;
        let step = (12.0 / t.ds) as u32;
        let mut round = found()
            .flat_map(|i| (1..=3).map(move |k| (i, k * step)))
            .flat_map(|(i, k)| [(i + k) % n, (i + n - k) % n]);
        best(&mut round)
            .filter(|q| q.0 .0 == 0.0)
            .map_or(first.1, |q| q.1)
    }

    /// 방호벽 안쪽이면 그 자리의 서킷 좌표와 노면.
    pub fn on_course(&self, x: f64, z: f64, y: f64) -> Option<Loc> {
        if self.depth(x, z) < 0.0 {
            return None;
        }
        let mut o = self.locate(x, z, y);
        let b = if o.d > 0.0 {
            &self.track.bl
        } else {
            &self.track.br
        };
        if o.d.abs() > self.track.lerp(b, o.i, o.f) {
            return None;
        }
        self.track.surface(&mut o);
        Some(o)
    }

    /// 구역 안의 땅.
    pub(super) fn level(&self, x: f64, z: f64, y: f64) -> Option<Ground> {
        if self.depth(x, z) < 0.0 {
            return None;
        }
        let mut o = self.locate(x, z, y);
        let h = self.terrain.ground(&self.track, x, z, y, &mut o);
        let (dx, dz) = if o.q > 0.0 {
            let g = &self.terrain;
            let e = 2.0;
            (
                (g.h(x + e, z) - g.h(x - e, z)) / (2.0 * e),
                (g.h(x, z + e) - g.h(x, z - e)) / (2.0 * e),
            )
        } else {
            (o.sl * o.ax + o.sd * o.az, o.sl * o.az - o.sd * o.ax)
        };
        Some(Ground {
            h,
            dx,
            dz,
            surf: o.surf,
            e: o.e,
            spot: Spot::Outside,
        })
    }

    /// 방호벽. 진입로가 지나는 곳은 비운다.
    pub(super) fn walls(&self, out: &mut Vec<Wall>) {
        let t = &*self.track;
        const STEP: usize = 2;
        for left in [true, false] {
            let at = |i: usize| {
                let b = f64::from(if left { t.bl[i] } else { t.br[i] });
                let d = if left { b } else { -b };
                let o = t.at(i as f64, d);
                [o.x, o.y, o.z]
            };
            for i in (0..t.n).step_by(STEP) {
                let j = (i + STEP) % t.n;
                if t.open_at(left, i) || t.open_at(left, j) {
                    continue;
                }
                let (a, b) = (at(i), at(j));
                out.push(Wall {
                    a: [a[0], a[2]],
                    b: [b[0], b[2]],
                    y0: a[1].min(b[1]) - 1.0,
                    y1: a[1].max(b[1]) + 1.3,
                });
            }
        }
    }
}
