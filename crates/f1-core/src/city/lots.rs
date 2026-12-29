//! 블록 안의 건물 배치.

use super::plan::{Zone, RESERVED};
use super::{heading, land, warp, City};
use crate::jsmath::Lcg;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// 유리 커튼월 고층.
    Glass,
    /// 돌과 창이 번갈아 있는 사무실.
    Office,
    /// 1층 상가가 있는 근린 건물. 간판이 붙는다.
    Shop,
    /// 아파트.
    Flat,
    /// 주택.
    House,
    Warehouse,
    /// 고층 건물의 아랫단.
    Podium,
    Dome,
    Kiosk,
}

/// 건물: 밑면이 거의 직사각형인 기둥.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Building {
    pub c: [f64; 2],
    /// `u`, `v` 방향의 반 크기 (m).
    pub half: [f64; 2],
    /// `u` 방향의 각도 (`atan2(dz, dx)`).
    pub ang: f64,
    /// 바닥 높이.
    pub y: f64,
    pub h: f64,
    pub style: Style,
    pub seed: u32,
    /// 길에 닿은 면: -u, +u, -v, +v.
    pub front: [bool; 4],
    /// 바닥의 네 꼭짓점 `(x, z)`: -u-v, +u-v, +u+v, -u+v.
    pub k: [[f64; 2]; 4],
}

struct Lots<'a> {
    city: &'a City,
    rng: Lcg,
    out: Vec<Building>,
}

impl Lots<'_> {
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.rng.next_f64()
    }

    /// 격자 사각형에 건물을 세운다. 길이나 비워 둔 자리와 겹치면 세우지 않는다.
    fn put(&mut self, [u0, v0, u1, v1]: [f64; 4], h: f64, style: Style, front: [bool; 4]) -> bool {
        let seed = (self.rng.next_f64() * 4_294_967_295.0) as u32;
        let (u, v) = ((u0 + u1) * 0.5, (v0 + v1) * 0.5);
        let over = |r: &[f64; 4]| u1 > r[0] && u0 < r[2] && v1 > r[1] && v0 < r[3];
        let taken = if self.city.open {
            super::venue::lots().any(|r| over(&r))
        } else {
            RESERVED.iter().any(over)
        };
        if taken {
            return false;
        }
        let c = warp(u, v);
        // 변환이 늘인 만큼 크기를 맞춘다
        let size = |a: [f64; 2], b: [f64; 2]| crate::jsmath::hypot(b[0] - a[0], b[1] - a[1]) * 0.5;
        let mut b = Building {
            c,
            half: [
                size(warp(u0, v), warp(u1, v)),
                size(warp(u, v0), warp(u, v1)),
            ],
            ang: heading(u, v),
            y: f64::MAX,
            h,
            style,
            seed,
            front,
            k: [[u0, v0], [u1, v0], [u1, v1], [u0, v1]].map(|[u, v]| warp(u, v)),
        };
        let k = b.k;
        for i in 0..4 {
            let (p, q) = (k[i], k[(i + 1) % 4]);
            for j in 0..12 {
                let f = f64::from(j) / 12.0;
                let (x, z) = (p[0] + (q[0] - p[0]) * f, p[1] + (q[1] - p[1]) * f);
                if self.city.strips_at(x, z, 1.0).next().is_some() {
                    return false;
                }
            }
            b.y = b.y.min(land(p[0], p[1], v)[0]);
        }
        self.out.push(b);
        true
    }

    /// 길을 따라 늘어선 건물 두 줄. `along`이면 `u` 방향.
    fn rows(
        &mut self,
        r: [f64; 4],
        depth: [f64; 2],
        width: [f64; 2],
        h: [f64; 2],
        style: Style,
        gap: f64,
    ) {
        let along = r[2] - r[0] >= r[3] - r[1];
        let (a0, a1, b0, b1) = if along {
            (r[0], r[2], r[1], r[3])
        } else {
            (r[1], r[3], r[0], r[2])
        };
        for far in [false, true] {
            let mut a = a0;
            while a < a1 - width[0] * 0.8 {
                let mut w = self.range(width[0], width[1]);
                if a1 - a - w < width[0] {
                    w = a1 - a;
                }
                let d = self.range(depth[0], depth[1]).min((b1 - b0) * 0.5 - 2.0);
                let (p, q) = if far { (b1 - d, b1) } else { (b0, b0 + d) };
                let t = self.rng.next_f64();
                let height = h[0] + (h[1] - h[0]) * t * t;
                let (first, last) = (a == a0, a + w >= a1 - 0.1);
                let end = a + w - if last { 0.0 } else { gap };
                if along {
                    self.put([a, p, end, q], height, style, [first, last, !far, far]);
                } else {
                    self.put([p, a, q, end], height, style, [!far, far, first, last]);
                }
                a += w;
            }
        }
    }

    /// 두 줄 사이의 옆면을 채우는 상가.
    fn ends(&mut self, r: [f64; 4], corner: f64, depth: [f64; 2]) {
        let along = r[2] - r[0] >= r[3] - r[1];
        let (a0, a1, b0, b1) = if along {
            (r[1] + corner, r[3] - corner, r[0], r[2])
        } else {
            (r[0] + corner, r[2] - corner, r[1], r[3])
        };
        let n = ((a1 - a0) / 21.0).round() as usize;
        for far in [false, true] {
            for i in 0..n {
                let w = (a1 - a0) / n as f64;
                let (a, b) = (a0 + w * i as f64, a0 + w * (i + 1) as f64);
                let d = self.range(depth[0], depth[1]);
                let (p, q) = if far { (b1 - d, b1) } else { (b0, b0 + d) };
                let t = self.rng.next_f64();
                let h = 10.0 + 24.0 * t * t;
                if along {
                    self.put([p, a, q, b], h, Style::Shop, [!far, far, false, false]);
                } else {
                    self.put([a, p, b, q], h, Style::Shop, [false, false, !far, far]);
                }
            }
        }
    }

    fn towers(&mut self, r: [f64; 4]) {
        let along = r[2] - r[0] >= r[3] - r[1];
        let (len, wide) = if along {
            (r[2] - r[0], r[3] - r[1])
        } else {
            (r[3] - r[1], r[2] - r[0])
        };
        let n = (len / 58.0).round().max(1.0) as usize;
        let k = if wide > 105.0 { 2 } else { 1 };
        for i in 0..n {
            for j in 0..k {
                let cut = |a: f64, b: f64, i: usize, n: usize| {
                    let w = (b - a) / n as f64;
                    let inset = if n > 1 { 3.0 } else { 0.0 };
                    [
                        a + w * i as f64 + if i > 0 { inset } else { 0.0 },
                        a + w * (i + 1) as f64 - if i + 1 < n { inset } else { 0.0 },
                    ]
                };
                let (a, b) = if along {
                    (cut(r[0], r[2], i, n), cut(r[1], r[3], j, k))
                } else {
                    (cut(r[0], r[2], j, k), cut(r[1], r[3], i, n))
                };
                let q = [a[0], b[0], a[1], b[1]];
                let base = self.range(9.0, 19.0);
                if !self.put(q, base, Style::Podium, [true; 4]) {
                    continue;
                }
                let (du, dv) = (q[2] - q[0], q[3] - q[1]);
                let (u, v) = ((q[0] + q[2]) * 0.5, (q[1] + q[3]) * 0.5);
                let core = 1.0 - (((u - 60.0) / 520.0).powi(2) + ((v + 230.0) / 420.0).powi(2));
                let t = self.rng.next_f64();
                let h = 48.0 + 95.0 * t + 110.0 * core.max(0.0) * self.rng.next_f64();
                let (fu, fv) = (self.range(0.12, 0.24), self.range(0.12, 0.24));
                let style = if self.rng.next_f64() < 0.6 {
                    Style::Glass
                } else {
                    Style::Office
                };
                let top = [
                    q[0] + du * fu,
                    q[1] + dv * fv,
                    q[2] - du * fu,
                    q[3] - dv * fv,
                ];
                self.put(top, h, style, [false; 4]);
                // 위로 갈수록 좁아지는 고층
                if h > 130.0 {
                    let s = 0.16;
                    let (tu, tv) = ((top[2] - top[0]) * s, (top[3] - top[1]) * s);
                    let r = [top[0] + tu, top[1] + tv, top[2] - tu, top[3] - tv];
                    let more = self.range(18.0, 46.0);
                    self.put(r, h + more, style, [false; 4]);
                }
            }
        }
    }

    fn block(&mut self, zone: Zone, r: [f64; 4]) {
        let (du, dv) = (r[2] - r[0], r[3] - r[1]);
        match zone {
            Zone::Tower => self.towers(r),
            Zone::Shops => {
                self.rows(
                    r,
                    [20.0, 28.0],
                    [15.0, 30.0],
                    [11.0, 46.0],
                    Style::Shop,
                    0.0,
                );
                self.ends(r, 31.0, [16.0, 22.0]);
                let m = 40.0;
                let q = [r[0] + m, r[1] + m, r[2] - m, r[3] - m];
                if du.min(dv) > 2.0 * m + 26.0 {
                    self.rows(
                        q,
                        [13.0, 20.0],
                        [16.0, 28.0],
                        [8.0, 24.0],
                        Style::House,
                        4.0,
                    );
                }
            }
            Zone::Houses => {
                self.rows(
                    r,
                    [13.0, 17.0],
                    [12.0, 18.0],
                    [7.0, 15.0],
                    Style::House,
                    2.0,
                );
                if du.min(dv) > 82.0 {
                    let m = 27.0;
                    let q = [r[0] + m, r[1] + m, r[2] - m, r[3] - m];
                    self.rows(
                        q,
                        [13.0, 16.0],
                        [13.0, 18.0],
                        [7.0, 13.0],
                        Style::House,
                        3.0,
                    );
                }
            }
            Zone::Flats => {
                let k = ((dv - 14.0) / 46.0).floor().max(0.0) as usize + 1;
                let n = (du / 74.0).round().max(1.0) as usize;
                let h = self.range(42.0, 78.0);
                for j in 0..k {
                    let v = if k > 1 {
                        r[1] + (dv - 13.0) * j as f64 / (k - 1) as f64
                    } else {
                        r[1]
                    };
                    for i in 0..n {
                        let w = du / n as f64;
                        let u = r[0] + w * i as f64;
                        let up = self.range(0.0, 3.0).floor() * 3.0;
                        self.put(
                            [u + 5.0, v, u + w - 5.0, v + 13.0],
                            h + up,
                            Style::Flat,
                            [false; 4],
                        );
                    }
                }
            }
            Zone::Harbour => {
                let n = (du / 62.0).floor().max(1.0) as usize;
                let k = (dv / 78.0).floor().max(1.0) as usize;
                for i in 0..n {
                    for j in 0..k {
                        // 빈 자리는 컨테이너 야적장이다
                        if (i + j * 2) % 3 == 2 {
                            self.rng.next_f64();
                            continue;
                        }
                        let (w, d) = (du / n as f64, dv / k as f64);
                        let (u, v) = (r[0] + w * i as f64, r[1] + d * j as f64);
                        let h = self.range(9.0, 14.0);
                        self.put(
                            [u + 6.0, v + 9.0, u + w - 6.0, v + d - 9.0],
                            h,
                            Style::Warehouse,
                            [true; 4],
                        );
                    }
                }
            }
            Zone::Dome => {
                let (u, v) = ((r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5);
                let k = 66.0;
                self.put([u - k, v - k, u + k, v + k], 44.0, Style::Dome, [false; 4]);
            }
            Zone::Waterfront => {
                let mut u = r[0] + 40.0;
                while u < r[2] - 40.0 {
                    self.put([u, 446.0, u + 9.0, 452.0], 3.6, Style::Kiosk, [true; 4]);
                    u += 118.0;
                }
            }
            Zone::Park | Zone::Plaza => {}
        }
    }
}

pub fn fill(city: &City) -> Vec<Building> {
    let mut l = Lots {
        city,
        rng: Lcg(0x4a11_0905),
        out: Vec::new(),
    };
    for b in &city.blocks {
        let m = b.walk + 0.8;
        l.block(b.zone, [b.u0 + m, b.v0 + m, b.u1 - m, b.v1 - m]);
    }
    l.out
}
