//! 지형 격자, 관중석/건물/나무 배치, 보행용 지면 높이 (`terrain.js`).
//!
//! 원본과 달리 [`Terrain`]은 트랙을 들고 있지 않다. 트랙이 필요한 메서드에는
//! 만들 때 쓴 [`Track`]을 넘긴다.

use std::collections::HashMap;
use std::sync::Arc;

use crate::circuits::Mark;
use crate::city::City;
use crate::jsmath::{self, clamp, hypot, sin, smooth, Lcg};
use crate::track::{Loc, Track};

fn h2(x: f64, y: f64) -> f64 {
    let s = sin(x * 127.1 + y * 311.7) * 43758.5453;
    s - s.floor()
}

/// 값 노이즈 (`noise`).
pub fn noise(x: f64, y: f64) -> f64 {
    let (i, j) = (x.floor(), y.floor());
    let (f, g) = (x - i, y - j);
    let u = f * f * (3.0 - 2.0 * f);
    let v = g * g * (3.0 - 2.0 * g);
    (h2(i, j) * (1.0 - u) + h2(i + 1.0, j) * u) * (1.0 - v)
        + (h2(i, j + 1.0) * (1.0 - u) + h2(i + 1.0, j + 1.0) * u) * v
}

/// 4옥타브 노이즈 (`fbm`).
pub fn fbm(x: f64, y: f64) -> f64 {
    noise(x, y) * 0.53
        + noise(x * 2.1 + 7.0, y * 2.1) * 0.27
        + noise(x * 4.3, y * 4.3 + 3.0) * 0.14
        + noise(x * 9.0, y * 9.0) * 0.06
}

/// 관중석.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stand {
    /// 시작 샘플.
    pub i0: usize,
    /// 길이 (샘플 수).
    pub m: usize,
    /// +1 왼쪽, -1 오른쪽.
    pub sg: f64,
    /// 깊이 (m).
    pub dep: f64,
    /// 높이 (m).
    pub hh: f64,
    pub roof: bool,
    /// 방호벽에서 떨어진 거리.
    pub off: f64,
}

/// 피트 건물 (`pitB`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PitBuilding {
    pub s0: f64,
    pub s1: f64,
    pub off: f64,
    pub dep: f64,
    pub h: f64,
    pub side: f64,
}

/// 트랙 주변 지형.
#[derive(Debug, Clone)]
pub struct Terrain {
    /// 격자 간격 (m).
    pub c: f64,
    /// 격자 가로/세로 점 수 (원본 `W`, `H`).
    pub w: usize,
    pub h: usize,
    pub x0: f64,
    pub z0: f64,
    pub x1: f64,
    pub z1: f64,
    /// 방호벽까지 거리 격자 (`w * h`).
    pub e: Vec<f32>,
    /// 높이 격자 (`w * h`).
    pub g: Vec<f32>,
    /// 방호벽 바깥 평지 폭: `[0]` 왼쪽, `[1]` 오른쪽.
    pub ap: [Vec<f32>; 2],
    pub stands: Vec<Stand>,
    pub pit_b: PitBuilding,
    /// 나무 `[x, y, z, 크기, r, 회전]`의 반복.
    pub trees: Vec<f32>,
    cells: HashMap<(i64, i64), Vec<usize>>,
    /// 도시 서킷에서 방호벽 바깥의 땅.
    city: Option<Arc<City>>,
}

const APRON_CELL: f64 = 30.0;

#[inline]
fn at32(a: &[f32], i: usize) -> f64 {
    f64::from(a[i])
}

impl Terrain {
    /// `new Terrain(T)`. 원본의 `dens` 인수는 쓰이지 않아 옮기지 않았다.
    pub fn new(t: &Track) -> Self {
        if t.city.is_some() {
            return crate::city::street::terrain(t);
        }
        let n = t.n;
        let look = &t.meta.look;
        let (mut x0, mut x1, mut z0, mut z1) = (1e9, -1e9, 1e9, -1e9);
        for i in 0..n {
            x0 = jsmath::min(x0, at32(&t.px, i));
            x1 = jsmath::max(x1, at32(&t.px, i));
            z0 = jsmath::min(z0, at32(&t.pz, i));
            z1 = jsmath::max(z1, at32(&t.pz, i));
        }
        let margin = 420.0;
        x0 -= margin;
        x1 += margin;
        z0 -= margin;
        z1 += margin;
        let c = jsmath::max(9.0, jsmath::max(x1 - x0, z1 - z0) / 380.0);
        let w = ((x1 - x0) / c).ceil() as usize + 1;
        let h = ((z1 - z0) / c).ceil() as usize + 1;

        let mut terrain = Terrain {
            c,
            w,
            h,
            x0,
            z0,
            x1: x0 + (w - 1) as f64 * c,
            z1: z0 + (h - 1) as f64 * c,
            e: vec![1e3; w * h],
            g: vec![0.0; w * h],
            ap: [vec![0.0; n], vec![0.0; n]],
            stands: Vec::new(),
            pit_b: PitBuilding::default(),
            trees: Vec::new(),
            cells: HashMap::new(),
            city: None,
        };
        terrain.aprons(t);

        let mut b = vec![0.0_f32; w * h];
        let reach = 46.0;
        // 원본은 여기서 `x0`(여백 적용 값)와 `c`를 쓴다.
        for i in (0..n).step_by(2) {
            for sg in [1.0, -1.0] {
                let bw = at32(if sg > 0.0 { &t.bl } else { &t.br }, i);
                let hy = at32(&t.py, i) + terrain.edge_y(t, i, sg);
                let (px, pz) = (at32(&t.px, i), at32(&t.pz, i));
                let r = bw + reach;
                let a0 = jsmath::max(0.0, ((px - r - x0) / c).floor()) as usize;
                let a1 = jsmath::min((w - 1) as f64, ((px + r - x0) / c).ceil()) as usize;
                let b0 = jsmath::max(0.0, ((pz - r - z0) / c).floor()) as usize;
                let b1 = jsmath::min((h - 1) as f64, ((pz + r - z0) / c).ceil()) as usize;
                let (tx, tz) = (at32(&t.tx, i), at32(&t.tz, i));
                for v in b0..=b1 {
                    for u in a0..=a1 {
                        let dx = x0 + u as f64 * c - px;
                        let dz = z0 + v as f64 * c - pz;
                        let d = (dx * tz - dz * tx) * sg;
                        if d < 0.0 {
                            continue;
                        }
                        let al = (dx * tx + dz * tz).abs();
                        if al > r * 0.7 {
                            continue;
                        }
                        let q = hypot(dx, dz) - bw;
                        let k = v * w + u;
                        let e = f64::from(terrain.e[k]);
                        if q < e - 0.01 {
                            if e < 14.0 && f64::from(b[k]) < hy - 3.0 {
                                continue;
                            }
                            terrain.e[k] = q as f32;
                            b[k] = hy as f32;
                        } else if q < 14.0 && hy < f64::from(b[k]) - 3.0 {
                            terrain.e[k] = q as f32;
                            b[k] = hy as f32;
                        }
                    }
                }
            }
        }

        // 먼 곳: 거리 가중 보간과 언덕
        let st = jsmath::max(1.0, jsmath::round(38.0 / t.ds)) as usize;
        let samples: Vec<[f64; 3]> = (0..n)
            .step_by(st)
            .map(|i| [at32(&t.px, i), at32(&t.py, i), at32(&t.pz, i)])
            .collect();
        let hl = look.hills;
        let (x1p, z1p) = (x1, z1);
        // 원본의 `cx`, `cz`는 쓰이지 않는다.
        let _ = (x1p, z1p);
        for v in 0..h {
            for u in 0..w {
                let x = x0 + u as f64 * c;
                let z = z0 + v as f64 * c;
                let k = v * w + u;
                let q = f64::from(terrain.e[k]);
                let bk = f64::from(b[k]);
                let height = if q < 0.0 {
                    bk - 1.7
                } else {
                    let (mut sw, mut sh, mut md) = (0.0, 0.0, 1e9);
                    if q > 5.0 {
                        for s in &samples {
                            let (dx, dz) = (s[0] - x, s[2] - z);
                            let d2 = dx * dx + dz * dz + 60.0;
                            let wt = 1.0 / (d2 * d2.sqrt());
                            sw += wt;
                            sh += wt * s[1];
                            if d2 < md {
                                md = d2;
                            }
                        }
                    }
                    let md = f64::sqrt(md);
                    let far = if q > 5.0 { sh / sw } else { bk };
                    let tt = smooth(9.0, 60.0, if q > 900.0 { md } else { q });
                    let hill = (fbm(x / 420.0 + 3.0, z / 420.0 + 9.0) - 0.42)
                        * 2.0
                        * hl
                        * smooth(50.0, 420.0, md)
                        + (fbm(x / 60.0, z / 60.0) - 0.5) * 2.4 * tt;
                    let rim = match look.mark {
                        Some(Mark::Sea) => {
                            -40.0
                                * smooth(x0 + 330.0, x0 + 180.0, x)
                                * (if x < x0 + 330.0 { 1.0 } else { 0.0 })
                        }
                        Some(Mark::Dome) => -11.0 * smooth(75.0, 135.0, md),
                        _ => 0.0,
                    };
                    let mut height =
                        (if q < 900.0 { bk } else { far }) * (1.0 - tt) + far * tt + hill - 0.12
                            + rim * tt;
                    if q < 9.0 {
                        height = jsmath::min(
                            height,
                            bk - 0.12 + (if q > 4.0 { 0.0 } else { -0.9 * (1.0 - q / 4.0) }),
                        );
                    }
                    height
                };
                terrain.g[k] = height as f32;
            }
        }
        terrain.place(t);
        terrain
    }

    /// 도시 서킷의 지형: 높이는 `h`가 정하고 나무는 없다.
    pub fn street(
        t: &Track,
        stands: Vec<Stand>,
        pit_b: PitBuilding,
        margin: f64,
        h: impl Fn(f64, f64) -> f64,
    ) -> Self {
        let bounds = |a: &[f32]| {
            a.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &v| {
                (lo.min(f64::from(v)), hi.max(f64::from(v)))
            })
        };
        let ((x0, x1), (z0, z1)) = (bounds(&t.px), bounds(&t.pz));
        let c = 14.0;
        let (x0, z0) = (x0 - margin, z0 - margin);
        let w = ((x1 + margin - x0) / c).ceil() as usize + 1;
        let rows = ((z1 + margin - z0) / c).ceil() as usize + 1;
        let g = (0..w * rows)
            .map(|k| h(x0 + (k % w) as f64 * c, z0 + (k / w) as f64 * c) as f32)
            .collect();
        Terrain {
            c,
            w,
            h: rows,
            x0,
            z0,
            x1: x0 + (w - 1) as f64 * c,
            z1: z0 + (rows - 1) as f64 * c,
            e: vec![0.0; w * rows],
            g,
            ap: [vec![0.35; t.n], vec![0.35; t.n]],
            stands,
            pit_b,
            trees: Vec::new(),
            cells: HashMap::new(),
            city: None,
        }
    }

    /// `rect` 안만 남기고 높이를 `f(x, z, h)`로 바꾼다. 나무도 땅을 따라간다.
    pub(crate) fn settle(&mut self, rect: [f64; 4], f: impl Fn(f64, f64, f64) -> f64) {
        let cell = |v: f64| (v / self.c).floor().max(0.0) as usize;
        let (a, b) = (cell(rect[0] - self.x0), cell(rect[1] - self.z0));
        let w = (cell(rect[2] - self.x0) + 2).min(self.w) - a;
        let h = (cell(rect[3] - self.z0) + 2).min(self.h) - b;
        let pick = |v: &[f32]| -> Vec<f32> {
            (0..w * h)
                .map(|k| v[(b + k / w) * self.w + a + k % w])
                .collect()
        };
        let (e, mut g) = (pick(&self.e), pick(&self.g));
        let (x0, z0) = (self.x0 + a as f64 * self.c, self.z0 + b as f64 * self.c);
        for (k, v) in g.iter_mut().enumerate() {
            let (x, z) = (x0 + (k % w) as f64 * self.c, z0 + (k / w) as f64 * self.c);
            *v = f(x, z, f64::from(*v)) as f32;
        }
        (self.e, self.g, self.w, self.h) = (e, g, w, h);
        (self.x0, self.z0) = (x0, z0);
        self.x1 = x0 + (w - 1) as f64 * self.c;
        self.z1 = z0 + (h - 1) as f64 * self.c;
        self.clear_trees(|x, z| {
            x > rect[0] + 4.0 && x < rect[2] - 4.0 && z > rect[1] + 4.0 && z < rect[3] - 4.0
        });
    }

    /// `keep`이 아닌 나무를 뺀다.
    pub(crate) fn clear_trees(&mut self, keep: impl Fn(f64, f64) -> bool) {
        let mut out = Vec::with_capacity(self.trees.len());
        for q in self.trees.as_chunks::<6>().0 {
            let (x, z) = (f64::from(q[0]), f64::from(q[2]));
            if keep(x, z) {
                let y = (self.h(x, z) - 0.15) as f32;
                out.extend([q[0], y, q[2], q[3], q[4], q[5]]);
            }
        }
        self.trees = out;
    }

    pub(crate) fn with_city(mut self, city: Arc<City>) -> Self {
        self.city = Some(city);
        self
    }

    /// 방호벽 위치의 도로 중심 대비 높이 (`edgeY`).
    pub fn edge_y(&self, t: &Track, i: usize, sg: f64) -> f64 {
        let left = sg > 0.0;
        let w = at32(if left { &t.wl } else { &t.wr }, i);
        let b = at32(if left { &t.bl } else { &t.br }, i);
        let bk = at32(&t.bank, i);
        bk * sg * w + (bk * 0.35 - sg * 0.012) * sg * (b - w)
    }

    /// 60 m 넘게 떨어진 다른 구간의 방호벽까지 거리 (최대 90, `gapAt`).
    pub fn gap_at(&self, t: &Track, x: f64, z: f64, i: usize) -> f64 {
        let n = t.n;
        let mut g = 90.0;
        let (a, b) = (
            (x / APRON_CELL).floor() as i64,
            (z / APRON_CELL).floor() as i64,
        );
        for u in -3..=3 {
            for v in -3..=3 {
                let Some(list) = self.cells.get(&(a + u, b + v)) else {
                    continue;
                };
                for &j in list {
                    let steps = j.abs_diff(i);
                    let ds = steps.min(n - steps) as f64 * t.ds;
                    if ds < 60.0 {
                        continue;
                    }
                    let dx = x - at32(&t.px, j);
                    let dz = z - at32(&t.pz, j);
                    let sd = dx * at32(&t.tz, j) - dz * at32(&t.tx, j);
                    let barrier = if sd > 0.0 { &t.bl } else { &t.br };
                    g = jsmath::min(g, hypot(dx, dz) - at32(barrier, j));
                }
            }
        }
        g
    }

    /// 방호벽 바깥 평지 폭 (`aprons`).
    fn aprons(&mut self, t: &Track) {
        let n = t.n;
        for i in (0..n).step_by(2) {
            let q = (
                (at32(&t.px, i) / APRON_CELL).floor() as i64,
                (at32(&t.pz, i) / APRON_CELL).floor() as i64,
            );
            self.cells.entry(q).or_default().push(i);
        }
        for (side, sg) in [1.0, -1.0].into_iter().enumerate() {
            let b = if sg > 0.0 { &t.bl } else { &t.br };
            let mut r = vec![0.0_f32; n];
            for i in (0..n).step_by(3) {
                let d = sg * at32(b, i);
                let x = at32(&t.px, i) + at32(&t.tz, i) * d;
                let z = at32(&t.pz, i) - at32(&t.tx, i) * d;
                let k = sg * at32(&t.k, i);
                let mut g = clamp(self.gap_at(t, x, z, i) * 0.5, 0.3, 6.0);
                if k > 0.003 {
                    g = jsmath::min(g, jsmath::max(0.3, 0.9 / k - at32(b, i)));
                }
                for c in &t.cross {
                    let steps = i.abs_diff(c.up);
                    let ds = steps.min(n - steps) as f64 * t.ds;
                    if ds < 50.0 {
                        g = 0.35;
                    }
                }
                for v in &mut r[i..n.min(i + 3)] {
                    *v = g as f32;
                }
            }
            for (i, ap) in self.ap[side].iter_mut().enumerate() {
                let mut m = 9.0;
                for j in 0..9 {
                    m = jsmath::min(m, at32(&r, (i + n + j - 4) % n));
                }
                *ap = m as f32;
            }
        }
    }

    /// 지형 높이 (`h`).
    pub fn h(&self, x: f64, z: f64) -> f64 {
        let (c, w) = (self.c, self.w);
        let u = clamp((x - self.x0) / c, 0.0, w as f64 - 1.001);
        let v = clamp((z - self.z0) / c, 0.0, self.h as f64 - 1.001);
        let i = jsmath::to_int32(u) as usize;
        let j = jsmath::to_int32(v) as usize;
        let (f, q) = (u - i as f64, v - j as f64);
        let k = j * w + i;
        let g = |k: usize| at32(&self.g, k);
        if f + q < 1.0 {
            g(k) + (g(k + 1) - g(k)) * f + (g(k + w) - g(k)) * q
        } else {
            g(k + w + 1)
                + (g(k + w) - g(k + w + 1)) * (1.0 - f)
                + (g(k + 1) - g(k + w + 1)) * (1.0 - q)
        }
    }

    /// 관중석, 피트 건물, 나무 배치 (`place`).
    // 원본의 `6.28`은 `TAU`가 아니다.
    #[allow(clippy::approx_constant)]
    fn place(&mut self, t: &Track) {
        let n = t.n;
        let look = &t.meta.look;
        let p = t.pit;
        let seed =
            t.id.encode_utf16()
                .fold(7_u32, |s, c| s.wrapping_mul(31).wrapping_add(u32::from(c)));
        let mut rng = Lcg(seed);
        let index = |s: f64| t.idx(jsmath::round(s / t.ds) as i64);

        // 메인 그랜드스탠드
        let room = |terrain: &Terrain, i: usize, sg: f64, dep: f64| {
            let b = if sg > 0.0 { &t.bl } else { &t.br };
            let d = sg * (at32(b, i) + 3.0 + dep);
            terrain.gap_at(
                t,
                at32(&t.px, i) + at32(&t.tz, i) * d,
                at32(&t.pz, i) - at32(&t.tx, i) * d,
                i,
            )
        };
        let add_stand =
            |terrain: &mut Terrain, s0: f64, len: f64, sg: f64, dep: f64, hh: f64, roof: bool| {
                let m = jsmath::round(len / t.ds) as usize;
                for q in (0..=m).step_by(6) {
                    let i = t.idx((index(s0) + q) as i64);
                    if room(terrain, i, sg, dep) < 2.0 || at32(&t.k, i).abs() > 0.012 {
                        return false;
                    }
                    for s in &terrain.stands {
                        let gap =
                            ((i as f64 - s.i0 as f64 + n as f64 * 1.5) % n as f64) - n as f64 / 2.0;
                        if s.sg == sg && gap.abs() < (s.m + 12) as f64 {
                            return false;
                        }
                    }
                }
                terrain.stands.push(Stand {
                    i0: index(s0),
                    m,
                    sg,
                    dep,
                    hh,
                    roof,
                    off: 3.0,
                });
                true
            };
        let mut s = -190.0;
        while s < 130.0 {
            add_stand(self, s, 76.0, -p.side, 17.0, 10.5, true);
            s += 82.0;
        }
        let slow = t
            .corners
            .iter()
            .enumerate()
            .filter(|(q, _)| q % 2 == 0 || t.meta.turns < 12)
            .map(|(_, c)| c);
        let mut made = 0;
        for c in slow {
            if made > 9 {
                break;
            }
            let k = jsmath::or(jsmath::sign(at32(&t.k, c.i)), 1.0);
            for (o, sg) in [(-70.0, -k), (40.0, -k), (-130.0, k)] {
                // 난수는 시도할 때마다 두 개씩 쓴다.
                let len = 46.0 + rng.next_f64() * 16.0;
                let roof = rng.next_f64() > 0.55;
                if add_stand(self, at32(&t.s, c.i) + o, len, sg, 11.0, 6.4, roof) {
                    made += 1;
                    break;
                }
            }
        }
        // 피트 건물
        {
            let mut ok = 0;
            let mut s = p.a + 25.0;
            while s < p.b - 15.0 {
                if room(self, index(s), p.side, 13.0) > 1.0 {
                    ok += 1;
                }
                s += 8.0;
            }
            self.pit_b = PitBuilding {
                s0: p.a + 25.0,
                s1: p.b - 15.0,
                off: 0.4,
                dep: if ok > 40 { 15.0 } else { 8.0 },
                h: 9.5,
                side: p.side,
            };
        }
        // 나무
        let area = (self.x1 - self.x0) * (self.z1 - self.z0);
        let want = jsmath::min(15000.0, area / 420.0 * look.dens);
        let mut tr: Vec<f32> = Vec::new();
        let c = self.c;
        let (mut q, mut g) = (0.0_f64, 0.0_f64);
        while q < want && g < want * 6.0 {
            g += 1.0;
            let x = self.x0 + rng.next_f64() * (self.x1 - self.x0);
            let z = self.z0 + rng.next_f64() * (self.z1 - self.z0);
            let u = jsmath::round((x - self.x0) / c) as usize;
            let v = jsmath::round((z - self.z0) / c) as usize;
            let e = at32(&self.e, v * self.w + u);
            if e < 11.0
                || look.mark == Some(Mark::Dome)
                    && at32(&self.g, v * self.w + u) < at32(&t.py, 0) - 3.2
            {
                continue;
            }
            if look.mark == Some(Mark::Sea) && x < self.x0 + 300.0 {
                continue;
            }
            let cl = fbm(x / 130.0 + 40.0, z / 130.0 + 11.0);
            let near = if e < 60.0 { 0.1 } else { 0.0 };
            let limit = if look.dens > 0.9 {
                0.4
            } else {
                0.52 - look.dens * 0.1
            };
            if cl + near < limit {
                continue;
            }
            if self.near_stand(t, x, z) {
                continue;
            }
            let y = self.h(x, z);
            if y < -25.0 {
                continue;
            }
            let size = 0.72 + rng.next_f64() * 0.75;
            let r = rng.next_f64();
            let rot = rng.next_f64() * 6.28;
            tr.extend([x, y - 0.15, z, size, r, rot].map(|v| v as f32));
            q += 1.0;
        }
        self.trees = tr;
    }

    /// 관중석이나 피트 건물 근처인지 (`nearStand`).
    pub fn near_stand(&self, t: &Track, x: f64, z: f64) -> bool {
        for s in &self.stands {
            let i = t.idx((s.i0 + (s.m >> 1)) as i64);
            if hypot(at32(&t.px, i) - x, at32(&t.pz, i) - z) < s.m as f64 * t.ds * 0.5 + 34.0 {
                let mut o = Loc::default();
                t.locate(x, z, i, &mut o);
                let b = at32(if s.sg > 0.0 { &t.bl } else { &t.br }, o.i);
                if o.d * s.sg > 0.0 && o.d.abs() - b < s.dep + 12.0 {
                    return true;
                }
            }
        }
        let p = self.pit_b;
        if hypot(at32(&t.px, 0) - x, at32(&t.pz, 0) - z) < 340.0 {
            let mut o = Loc::default();
            t.locate(x, z, 0, &mut o);
            let b = at32(if p.side > 0.0 { &t.bl } else { &t.br }, o.i);
            if o.d * p.side > 0.0 && o.d.abs() - b < 46.0 {
                return true;
            }
        }
        false
    }

    /// 보행/카메라용 지면 높이 (`ground`). `y`는 현재 발 높이, `o`는 호출자가 계속
    /// 들고 있는 [`Loc`]이며 `o.i`가 힌트다.
    pub fn ground(&self, t: &Track, x: f64, z: f64, y: f64, o: &mut Loc) -> f64 {
        t.locate(x, z, o.i, o);
        if let Some(c) = self.city.as_ref().filter(|_| t.roam) {
            return c.fill(x, z, y, o).h;
        }
        if o.d.abs() > 60.0 || o.far {
            o.far = o.d.abs() > 60.0;
            o.tick = o.tick.wrapping_add(1);
            if o.tick % 20 == 0 {
                let j = t.nearest_index(x, z);
                o.i = j;
                t.locate(x, z, j, o);
            }
        }
        let left = o.d > 0.0;
        let b = t.lerp(if left { &t.bl } else { &t.br }, o.i, o.f);
        let q = o.d.abs() - b;
        o.q = q;
        o.stand = None;
        let te = match &self.city {
            Some(c) if q > 0.0 => c.ground(x, z, y).h,
            _ => self.h(x, z),
        };
        if q <= 0.0 {
            t.surface(o);
            return o.h;
        }
        let sv = o.d;
        o.d = jsmath::sign(o.d) * b;
        t.surface(o);
        let hb = o.h;
        o.d = sv;
        o.surf = 2;
        let ap = at32(&self.ap[if left { 0 } else { 1 }], o.i);
        let mut h = if q < ap {
            hb
        } else if self.city.is_some() {
            te
        } else {
            jsmath::max(te, hb - (q - ap) * 0.9)
        };
        if q >= ap && q < 60.0 {
            h = jsmath::max(h, te);
        }
        for (si, s) in self.stands.iter().enumerate() {
            let r = t.idx(o.i as i64 - s.i0 as i64);
            if r <= s.m && (if left { 1.0 } else { -1.0 }) == s.sg {
                let dq = q - s.off;
                if dq > 0.0 && dq < s.dep {
                    h = hb + 1.2 + (dq / 0.85).floor() * (s.hh / (s.dep / 0.85));
                    o.stand = Some(si);
                    if dq < 0.9 {
                        h = hb + jsmath::min(1.2, dq * 1.6);
                    }
                }
            }
        }
        let p = self.pit_b;
        let s0 = t.s_signed(o.i);
        if left == (p.side > 0.0)
            && s0 > p.s0
            && s0 < p.s1
            && q > p.off - 0.3
            && q < p.off + p.dep + 0.3
        {
            if y > hb + p.h - 1.5 {
                h = hb + p.h;
            } else {
                h = hb;
                o.inside = q;
            }
        } else {
            o.inside = 0.0;
        }
        o.h = h;
        h
    }
}
