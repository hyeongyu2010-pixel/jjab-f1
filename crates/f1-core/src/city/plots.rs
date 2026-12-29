//! 도시 둘레에 놓은 기존 서킷들.
//!
//! 서킷을 하나 더 놓으려면 [`PLOTS`]에 한 줄을 더한다. 서킷은 평행 이동만 하고, 둘레의
//! 땅은 도시의 땅으로 이어진다. 방호벽 한 곳을 열고 진입로를 잇는다.

use std::sync::Arc;

use super::outer::even;
use super::{land, unwarp, warp, Ground, Spot, Wall};
use crate::circuits::circuit;
use crate::jsmath::{hypot, smooth};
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
    /// 진입로가 시작하는 격자 좌표.
    pub from: [f64; 2],
    /// 진입로가 지나는 점 (서킷 좌표).
    pub via: &'static [[f64; 2]],
}

pub const PLOTS: [Plot; 1] = [Plot {
    id: "monza",
    at: [100.0, -2800.0],
    gate: [-385.0, 934.0],
    side: 1.0,
    from: [0.0, -1400.0],
    via: &[[-110.0, 1290.0], [-170.0, 1080.0], [-255.0, 965.0]],
}];

/// 서킷 끝에서 구역의 경계까지.
const MARGIN: f64 = 260.0;
/// 도시의 땅으로 이어지는 폭: 방호벽에서 잰 거리.
const BLEND: [f64; 2] = [22.0, 165.0];
const HINT: f64 = 40.0;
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
    /// 칸마다 가까운 샘플.
    hints: Vec<u32>,
    cols: usize,
}

/// 도시의 땅 높이.
fn field(x: f64, z: f64) -> f64 {
    land(x, z, unwarp(x, z)[1])[0]
}

pub(super) fn place() -> Vec<Placed> {
    let raw = all_raw();
    std::thread::scope(|s| {
        let jobs: Vec<_> = PLOTS
            .iter()
            .map(|p| {
                let raw = raw.iter().find(|r| r.id == p.id).expect("circuit data");
                let meta = circuit(p.id).expect("circuit");
                s.spawn(move || Placed::new(p, Track::new(raw, meta)))
            })
            .collect();
        jobs.into_iter()
            .map(|j| j.join().expect("placed circuit"))
            .collect()
    })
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
        let up = field(gx + p.at[0], gz + p.at[1]) - f64::from(t.py[k]);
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
        let mut pts = vec![warp(p.from[0], p.from[1])];
        pts.extend(p.via.iter().map(|q| [q[0] + p.at[0], q[1] + p.at[1]]));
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
                .fold(1e9, |m: f64, s| m.min(hypot(s[0] - x, s[1] - z) - s[2]));
            let rim = (x - rect[0])
                .min(rect[2] - x)
                .min(z - rect[1])
                .min(rect[3] - z);
            let k = smooth(BLEND[0], BLEND[1], q).max(smooth(40.0, 12.0, rim));
            h + (field(x, z) - h) * k
        });
        let cols = ((rect[2] - rect[0]) / HINT) as usize + 1;
        let rows = ((rect[3] - rect[1]) / HINT) as usize + 1;
        let hints = (0..cols * rows)
            .map(|c| {
                let x = rect[0] + ((c % cols) as f64 + 0.5) * HINT;
                let z = rect[1] + ((c / cols) as f64 + 0.5) * HINT;
                t.nearest_index(x, z) as u32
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
                out.level(q[0], q[1], 0.0)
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
        let road = out.road.clone();
        let g = Arc::make_mut(&mut out.terrain);
        g.settle(rect, |x, z, h| {
            let d = road
                .iter()
                .map(|p| (hypot(p[0] - x, p[2] - z), p[1]))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match d {
                Some((d, y)) if d < ROAD_HALF + 9.0 => h.min(y - 0.12),
                _ => h,
            }
        });
        g.clear_trees(|x, z| {
            road.iter()
                .all(|p| hypot(p[0] - x, p[2] - z) > ROAD_HALF + 5.0)
        });
        out
    }

    /// 구역 안으로 들어온 거리. 밖이면 음수.
    pub fn depth(&self, x: f64, z: f64) -> f64 {
        let r = &self.rect;
        (x - r[0]).min(r[2] - x).min(z - r[1]).min(r[3] - z)
    }

    /// `(x, z)`의 서킷 좌표.
    pub fn locate(&self, x: f64, z: f64) -> Loc {
        let (a, b) = (
            ((x - self.rect[0]) / HINT) as usize,
            ((z - self.rect[1]) / HINT) as usize,
        );
        let k = (b * self.cols + a.min(self.cols - 1)).min(self.hints.len() - 1);
        let mut o = Loc::default();
        self.track.locate(x, z, self.hints[k] as usize, &mut o);
        o
    }

    /// 방호벽 안쪽이면 그 자리의 서킷 좌표와 노면.
    pub fn on_course(&self, x: f64, z: f64) -> Option<Loc> {
        if self.depth(x, z) < 0.0 {
            return None;
        }
        let mut o = self.locate(x, z);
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
        let mut o = self.locate(x, z);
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
