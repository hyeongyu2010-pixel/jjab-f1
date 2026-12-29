//! 서킷 모델 (`track.js`): 측량 중심선과 실측 고저차로 도로 단면, 연석, 런오프,
//! 방호벽을 만든다.
//!
//! 좌표: 월드는 Y-up, `px = X`, `py = 높이`, `pz = -Y`. 횡오프셋 `d`, 곡률 `k`,
//! 뱅크는 왼쪽이 +.

use std::collections::HashMap;

use crate::circuits::{Circuit, Trap};
use crate::jsmath::{self, cos, exp, hypot, pow, sin};
pub use crate::jsmath::{clamp, smooth};
use crate::track_data::{undelta, Jump, OffData, RawTrack};

/// 노면 종류 (`SURF`).
pub mod surf {
    pub const ROAD: u8 = 0;
    pub const KERB: u8 = 1;
    pub const GRASS: u8 = 2;
    pub const GRAVEL: u8 = 3;
    pub const RUNOFF: u8 = 4;
    pub const DIRT: u8 = 5;
    pub const MUD: u8 = 6;
    pub const SAND: u8 = 7;
}

/// 헐거운 노면인지 (`loose`).
#[inline]
pub fn loose(s: u8) -> bool {
    s > 4 || s == surf::GRASS || s == surf::GRAVEL
}

/// 난수 대용 해시 (`hash`).
pub fn hash(n: f64) -> f64 {
    let x = sin(n * 127.1 + 11.7) * 43758.5453;
    x - x.floor()
}

/// 주기 가우시안 평활화 (`gauss`).
pub fn gauss(a: &[f64], sig: f64) -> Vec<f64> {
    let n = a.len();
    let r = (sig * 3.0).ceil() as isize;
    let mut t = 0.0;
    let w: Vec<f64> = (-r..=r)
        .map(|i| {
            let g = exp(-((i * i) as f64) / (2.0 * sig * sig));
            t += g;
            g
        })
        .collect();
    (0..n)
        .map(|i| {
            let mut s = 0.0;
            for j in -r..=r {
                s += a[(i as isize + j + n as isize * 4) as usize % n] * w[(j + r) as usize];
            }
            s / t
        })
        .collect()
}

/// 주기 Catmull-Rom 2배 업샘플.
fn up2(a: &[f64]) -> Vec<f64> {
    let n = a.len();
    let mut o = vec![0.0; n * 2];
    for i in 0..n {
        let (p0, p1, p2, p3) = (a[(i + n - 1) % n], a[i], a[(i + 1) % n], a[(i + 2) % n]);
        o[2 * i] = p1;
        o[2 * i + 1] = (-p0 + 9.0 * p1 + 9.0 * p2 - p3) / 16.0;
    }
    o
}

/// 주기 창 `[-r, r]`의 누적 `f` (`extremum`).
fn extremum(a: &[f64], r: f64, f: fn(f64, f64) -> f64) -> Vec<f64> {
    let n = a.len() as isize;
    let r = r as isize;
    (0..n)
        .map(|i| {
            let mut m = a[i as usize];
            for j in -r..=r {
                m = f(m, a[((i + j + n) % n) as usize]);
            }
            m
        })
        .collect()
}

fn to_f32(a: &[f64]) -> Vec<f32> {
    a.iter().map(|&v| v as f32).collect()
}

#[inline]
fn at32(a: &[f32], i: usize) -> f64 {
    f64::from(a[i])
}

/// 코너 표지.
#[derive(Debug, Clone, PartialEq)]
pub struct Corner {
    /// 샘플 인덱스.
    pub i: usize,
    /// 코너 번호.
    pub num: String,
    /// 코너 이름 (없으면 빈 문자열).
    pub name: &'static str,
}

/// 피트 레인. `side`는 +1 왼쪽, -1 오른쪽. `a`, `b`는 출발선 기준 s (m).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pit {
    pub side: f64,
    pub a: f64,
    pub b: f64,
    pub off0: f64,
    pub off1: f64,
}

/// 입체교차 (스즈카).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cross {
    pub a: usize,
    pub b: usize,
    pub d: f64,
    pub up: usize,
    pub lo: usize,
    pub gap: f64,
}

/// 방호벽을 연 곳. 도시 둘레에 놓은 서킷에만 있다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gate {
    pub left: bool,
    /// 가운데 샘플과 반 길이 (샘플 수).
    pub at: usize,
    pub half: usize,
}

/// 위치 질의의 입출력 (원본의 `o` 객체). 바퀴, 보행자 등이 하나씩 들고 있으며
/// `i`는 다음 질의의 힌트가 된다.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Loc {
    /// 샘플 인덱스.
    pub i: usize,
    /// 샘플 사이 비율.
    pub f: f64,
    /// 횡오프셋 (+ 왼쪽).
    pub d: f64,
    /// 진행 방향 (x, z).
    pub ax: f64,
    pub az: f64,
    /// 노면 높이.
    pub h: f64,
    /// [`surf`]의 노면 종류.
    pub surf: u8,
    /// 도로 가장자리 바깥 거리.
    pub e: f64,
    /// 진행 방향 기울기.
    pub sl: f64,
    /// 횡 기울기.
    pub sd: f64,
    /// 노면 법선.
    pub nx: f64,
    pub ny: f64,
    pub nz: f64,
    /// [`Track::at`]이 채우는 월드 좌표.
    pub x: f64,
    pub y: f64,
    pub z: f64,
    // 아래는 `Terrain::ground`만 쓴다.
    /// 중심선에서 60 m 넘게 떨어짐.
    pub far: bool,
    /// 먼 곳에서 다시 찾기까지의 호출 횟수.
    pub tick: u32,
    /// 방호벽 바깥 거리.
    pub q: f64,
    /// 올라선 관중석 (`Terrain::stands`의 인덱스).
    pub stand: Option<usize>,
    /// 피트 건물 안이면 방호벽 바깥 거리, 아니면 0.
    pub inside: f64,
}

/// 빌드된 서킷. 배열 길이는 `n` (`s`만 `n + 1`).
#[derive(Debug, Clone)]
pub struct Track {
    pub id: String,
    pub meta: &'static Circuit,
    pub pole: f64,
    pub pole_note: Option<String>,
    pub n: usize,
    pub px: Vec<f32>,
    pub py: Vec<f32>,
    pub pz: Vec<f32>,
    pub tx: Vec<f32>,
    pub tz: Vec<f32>,
    pub wl: Vec<f32>,
    pub wr: Vec<f32>,
    /// 레이싱 라인의 횡오프셋.
    pub line: Vec<f32>,
    /// 0 포장, 1 마른 흙, 2 젖은 숲길.
    pub dirt: f64,
    pub jumps: Vec<Jump>,
    pub s: Vec<f32>,
    pub seg: Vec<f32>,
    pub len: f64,
    pub ds: f64,
    /// 점프대를 더하기 전 높이 (오프로드만).
    pub py0: Option<Vec<f32>>,
    /// AI 권장 속도 m/s (오프로드만).
    pub vcap: Option<Vec<f32>>,
    /// 구간별 노면 (오프로드만).
    pub rs: Option<Vec<u8>>,
    pub slope: Vec<f32>,
    /// 곡률 (+ 좌회전).
    pub k: Vec<f32>,
    pub corners: Vec<Corner>,
    pub bank: Vec<f32>,
    pub lx: Vec<f32>,
    pub lz: Vec<f32>,
    pub lk: Vec<f32>,
    pub lkv: Vec<f32>,
    pub lds: Vec<f32>,
    pub kerb_l: Vec<f32>,
    pub kerb_r: Vec<f32>,
    pub pit: Pit,
    /// 중심선에서 방호벽까지 거리.
    pub bl: Vec<f32>,
    pub br: Vec<f32>,
    /// 런오프 노면.
    pub tl: Vec<u8>,
    pub tr: Vec<u8>,
    pub cross: Vec<Cross>,
    /// 도시 안의 서킷 ([`crate::city`]). 다른 서킷에는 없다.
    pub city: Option<std::sync::Arc<crate::city::City>>,
    /// 도시 전체를 달리는 자유 주행. 중심선은 위치를 세는 데만 쓴다.
    pub roam: bool,
    pub gate: Option<Gate>,
}

type Cells = HashMap<(i64, i64), Vec<usize>>;

const CELL: f64 = 24.0;

impl Track {
    /// `new Track(raw, meta)`.
    pub fn new(raw: &RawTrack, meta: &'static Circuit) -> Self {
        let smoothed = |a: &[i32], sig: f64| gauss(&up2(&undelta(a, 50.0)), sig);
        let width = |a: &[i32]| {
            let v: Vec<f64> = a.iter().map(|&v| f64::from(v) / 10.0).collect();
            gauss(&up2(&v), 2.0)
        };
        let x = smoothed(&raw.x, 1.6);
        let y = smoothed(&raw.y, 1.6);
        let z = smoothed(&raw.z, 2.0);
        let wr = width(&raw.wr);
        let wl = width(&raw.wl);
        let line = smoothed(&raw.line, 2.5);
        let n = x.len();
        let px = to_f32(&x);
        let py = to_f32(&z);
        let pz: Vec<f32> = y.iter().map(|&v| -v as f32).collect();

        let (mut tx, mut tz) = (vec![0.0_f32; n], vec![0.0_f32; n]);
        let (mut s, mut seg) = (vec![0.0_f32; n + 1], vec![0.0_f32; n]);
        for i in 0..n {
            let (a, b) = ((i + n - 1) % n, (i + 1) % n);
            let (dx, dz) = (at32(&px, b) - at32(&px, a), at32(&pz, b) - at32(&pz, a));
            let l = hypot(dx, dz);
            tx[i] = (dx / l) as f32;
            tz[i] = (dz / l) as f32;
            seg[i] = hypot(at32(&px, b) - at32(&px, i), at32(&pz, b) - at32(&pz, i)) as f32;
            s[i + 1] = (at32(&s, i) + at32(&seg, i)) as f32;
        }
        let len = at32(&s, n);

        let mut t = Track {
            id: raw.id.clone(),
            meta,
            pole: raw.pole,
            pole_note: raw.pole_note.clone(),
            n,
            px,
            py,
            pz,
            tx,
            tz,
            wl: to_f32(&wl),
            wr: to_f32(&wr),
            line: to_f32(&line),
            dirt: meta.dirt,
            jumps: Vec::new(),
            s,
            seg,
            len,
            ds: len / n as f64,
            py0: None,
            vcap: None,
            rs: None,
            slope: Vec::new(),
            k: Vec::new(),
            corners: Vec::new(),
            bank: Vec::new(),
            lx: Vec::new(),
            lz: Vec::new(),
            lk: Vec::new(),
            lkv: Vec::new(),
            lds: Vec::new(),
            kerb_l: Vec::new(),
            kerb_r: Vec::new(),
            pit: Pit {
                side: jsmath::or(meta.pit, -1.0),
                a: -230.0,
                b: 175.0,
                off0: 4.6,
                off1: 17.5,
            },
            bl: Vec::new(),
            br: Vec::new(),
            tl: Vec::new(),
            tr: Vec::new(),
            cross: Vec::new(),
            city: None,
            roam: false,
            gate: None,
        };
        if let Some(off) = &raw.off {
            t.jumps = off.jumps.clone();
            t.offroad(off);
        }
        t.slope = (0..n)
            .map(|i| {
                ((at32(&t.py, (i + 1) % n) - at32(&t.py, (i + n - 1) % n)) / (2.0 * t.ds)) as f32
            })
            .collect();
        // 곡률: + = 좌회전
        let k: Vec<f64> = (0..n)
            .map(|i| {
                let (a, b) = ((i + n - 1) % n, (i + 1) % n);
                (at32(&t.tz, a) * at32(&t.tx, b) - at32(&t.tx, a) * at32(&t.tz, b)) / (2.0 * t.ds)
            })
            .collect();
        t.k = to_f32(&gauss(&k, 2.5));
        t.corners = raw
            .corners
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                let num = raw.cnum[i].clone();
                Corner {
                    i: jsmath::round(c / raw.length * n as f64) as usize % n,
                    name: meta.corner_name(&num),
                    num,
                }
            })
            .collect();
        t.build_bank();
        t.build_line();
        t.build_kerbs();
        t.build_runoff();
        if crate::city::street::circuit(meta.id).is_some() {
            crate::city::street::fit(&mut t);
        }
        t
    }

    /// 오프로드: 점프대와 연속 둔덕 높이, 구간별 노면, AI 권장 속도.
    // 원본의 `6.28318`은 `TAU`와 다르므로 그대로 쓴다.
    #[allow(clippy::approx_constant)]
    fn offroad(&mut self, o: &OffData) {
        let (n, len) = (self.n, self.len);
        self.py0 = Some(self.py.clone());
        let mut vcap = vec![1e3_f32; n];
        let mut rs = vec![surf::DIRT; n];
        let dist = |s: f64, a: f64| ((s - a) % len + len) % len;
        for j in &o.jumps {
            for (i, cap) in vcap.iter_mut().enumerate() {
                let s = at32(&self.s, i);
                let u = dist(s, j.s);
                let l = if j.n != 0.0 {
                    j.n * j.l
                } else {
                    j.up + j.top + j.dn
                };
                if dist(s + 26.0, j.s) < l + 20.0 {
                    *cap = jsmath::min(f64::from(*cap), j.v / 3.6) as f32;
                }
                if u > l {
                    continue;
                }
                let h = if j.n != 0.0 {
                    j.h * (0.5 - 0.5 * cos(u / j.l * 6.28318))
                } else if u < j.up {
                    j.h * pow(u / j.up, 1.65)
                } else if u < j.up + j.top {
                    j.h * (1.0 - 0.10 * smooth(0.0, 1.0, (u - j.up) / j.top))
                } else {
                    j.h * 0.9 * (1.0 - smooth(0.0, 1.0, (u - j.up - j.top) / j.dn))
                };
                self.py[i] = (at32(&self.py, i) + h) as f32;
            }
        }
        for z in &o.zones {
            for (i, r) in rs.iter_mut().enumerate() {
                if dist(at32(&self.s, i), z.a) < dist(z.b, z.a) {
                    *r = z.s;
                }
            }
        }
        self.vcap = Some(vcap);
        self.rs = Some(rs);
    }

    /// 흙길의 잔 요철: `(높이, 진행 방향 기울기)`. 원본은 기울기를 `this.rg`에
    /// 남긴다.
    pub fn rough(&self, s: f64, d: f64) -> (f64, f64) {
        let amp = (if self.dirt > 1.0 { 0.017 } else { 0.012 })
            * smooth(0.0, 24.0, jsmath::min(s, self.len - s));
        let a = s * 1.31 + d * 0.8;
        let b = s * 0.83 - d * 1.1 + 1.7;
        let c = s * 2.1 + d * 1.9 + 0.6;
        let rg = amp * (1.31 * cos(a) + 1.08 * cos(b) + 0.84 * cos(c));
        (amp * (sin(a) + 1.3 * sin(b) + 0.4 * sin(c)), rg)
    }

    /// 샘플 인덱스를 `[0, n)`으로 감는다.
    #[inline]
    pub fn idx(&self, i: i64) -> usize {
        i.rem_euclid(self.n as i64) as usize
    }

    /// 뱅크: + = 왼쪽이 높음 (우회전 뱅크).
    fn build_bank(&mut self) {
        let n = self.n;
        let mut b: Vec<f64> = (0..n)
            .map(|i| {
                if self.dirt != 0.0 {
                    clamp(-at32(&self.k, i) * 5.5, -0.13, 0.13)
                } else {
                    clamp(-at32(&self.k, i) * 2.2, -0.035, 0.035)
                }
            })
            .collect();
        for z in self.meta.bank {
            for (i, v) in b.iter_mut().enumerate() {
                let s = at32(&self.s, i);
                let w = smooth(z.a, z.a + z.r, s) * (1.0 - smooth(z.b - z.r, z.b, s));
                if w > 0.0 {
                    *v = *v * (1.0 - w) + w * z.v;
                }
            }
        }
        self.bank = to_f32(&gauss(&b, 8.0));
    }

    fn build_line(&mut self) {
        let n = self.n;
        self.lx = vec![0.0; n];
        self.lz = vec![0.0; n];
        for i in 0..n {
            let d = clamp(
                at32(&self.line, i),
                -at32(&self.wr, i) + 1.0,
                at32(&self.wl, i) - 1.0,
            );
            self.line[i] = d as f32;
            self.lx[i] = (at32(&self.px, i) + at32(&self.tz, i) * d) as f32;
            self.lz[i] = (at32(&self.pz, i) - at32(&self.tx, i) * d) as f32;
        }
        let h = 2;
        let (lx, lz) = (&self.lx, &self.lz);
        let k: Vec<f64> = (0..n)
            .map(|i| {
                let (a, b) = ((i + n - h) % n, (i + h) % n);
                let (ax, az) = (at32(lx, i) - at32(lx, a), at32(lz, i) - at32(lz, a));
                let (bx, bz) = (at32(lx, b) - at32(lx, i), at32(lz, b) - at32(lz, i));
                let (la, lb, lc) = (hypot(ax, az), hypot(bx, bz), hypot(ax + bx, az + bz));
                2.0 * (az * bx - ax * bz) / (la * lb * lc)
            })
            .collect();
        self.lk = to_f32(&gauss(&k, 2.2));
        let base = self.py0.as_ref().unwrap_or(&self.py);
        let lh: Vec<f64> = (0..n)
            .map(|i| at32(base, i) + at32(&self.bank, i) * at32(&self.line, i))
            .collect();
        let kv: Vec<f64> = (0..n)
            .map(|i| {
                (lh[(i + 3) % n] - 2.0 * lh[i] + lh[(i + n - 3) % n]) / (9.0 * self.ds * self.ds)
            })
            .collect();
        self.lkv = to_f32(&gauss(&kv, 4.0));
        self.lds = (0..n)
            .map(|i| {
                let b = (i + 1) % n;
                hypot(
                    at32(&self.lx, b) - at32(&self.lx, i),
                    at32(&self.lz, b) - at32(&self.lz, i),
                ) as f32
            })
            .collect();
    }

    fn build_kerbs(&mut self) {
        let abs: Vec<f64> = self.lk.iter().map(|&v| f64::from(v).abs()).collect();
        let ak = extremum(&abs, jsmath::round(28.0 / self.ds), jsmath::max);
        let kerb = |w: &[f32], sg: f64| -> Vec<f32> {
            let m: Vec<f64> = (0..self.n)
                .map(|i| {
                    if at32(w, i) - sg * at32(&self.line, i) < 2.7 && ak[i] > 1.0 / 330.0 {
                        1.0
                    } else {
                        0.0
                    }
                })
                .collect();
            let g = extremum(&extremum(&m, 7.0, jsmath::max), 5.0, jsmath::min);
            gauss(&g, 1.4)
                .iter()
                .map(|&g| {
                    if self.dirt != 0.0 {
                        0.0
                    } else {
                        smooth(0.35, 0.75, g) as f32
                    }
                })
                .collect()
        };
        let l = kerb(&self.wl, 1.0);
        let r = kerb(&self.wr, -1.0);
        self.kerb_l = l;
        self.kerb_r = r;
    }

    fn cell(&self, x: f64, z: f64) -> (i64, i64) {
        (
            (x / CELL).floor() as i64 + 2000,
            (z / CELL).floor() as i64 + 2000,
        )
    }

    fn build_runoff(&mut self) {
        let n = self.n;
        let mut cells: Cells = HashMap::new();
        for i in (0..n).step_by(2) {
            let q = self.cell(at32(&self.px, i), at32(&self.pz, i));
            cells.entry(q).or_default().push(i);
        }
        self.find_cross(&cells);
        let ks: Vec<f64> = self.k.iter().map(|&v| f64::from(v)).collect();
        let v: Vec<f64> = gauss(&ks, 6.0)
            .iter()
            .map(|&k| smooth(1.0 / 420.0, 1.0 / 90.0, k.abs()) * jsmath::sign(k))
            .collect();
        let r = jsmath::round(34.0 / self.ds);
        let pos = extremum(&v, r, jsmath::max);
        let neg = extremum(&v, r, jsmath::min);
        let (bl, tl) = self.barrier(&cells, &pos, &neg, 1.0);
        let (br, tr) = self.barrier(&cells, &pos, &neg, -1.0);
        self.bl = bl;
        self.tl = tl;
        self.br = br;
        self.tr = tr;
    }

    /// 다른 구간까지의 거리.
    fn near(&self, cells: &Cells, x: f64, z: f64, i: usize, y: f64) -> f64 {
        let n = self.n;
        let mut best = 1e9;
        let (a, b) = self.cell(x, z);
        for u in -2..=2 {
            for v in -2..=2 {
                let Some(list) = cells.get(&(a + u, b + v)) else {
                    continue;
                };
                for &j in list {
                    let steps = j.abs_diff(i);
                    let ds = steps.min(n - steps) as f64 * self.ds;
                    if ds < 70.0 || (at32(&self.py, j) - y).abs() > 4.2 && self.cross_zone(j, i) {
                        continue;
                    }
                    let d = hypot(at32(&self.px, j) - x, at32(&self.pz, j) - z)
                        - jsmath::max(at32(&self.wl, j), at32(&self.wr, j));
                    if d < best {
                        best = d;
                    }
                }
            }
        }
        best
    }

    /// 한쪽 방호벽 거리와 런오프 노면. `sg = +1`이 왼쪽.
    fn barrier(&self, cells: &Cells, pos: &[f64], neg: &[f64], sg: f64) -> (Vec<f32>, Vec<u8>) {
        let n = self.n;
        let m = self.meta;
        let left = sg > 0.0;
        let w = if left { &self.wl } else { &self.wr };
        let mut b = vec![0.0_f64; n];
        let mut t = vec![0_u8; n];
        for i in 0..n {
            let wi = at32(w, i);
            let out = if left { -neg[i] } else { pos[i] };
            let inn = if left { pos[i] } else { -neg[i] };
            let mut r = m.base + (m.wide - m.base) * jsmath::max(0.0, out) + 3.0 * inn;
            let kk = sg * at32(&self.k, i);
            if kk > 0.002 {
                r = jsmath::min(r, jsmath::max(2.5, 0.72 / kk - wi));
            }
            t[i] = if out > 0.22 {
                match m.trap {
                    Trap::Mix => {
                        let seed = (i / 160) as f64 + if left { 7.0 } else { 0.0 };
                        if hash(seed) > 0.5 {
                            surf::GRAVEL
                        } else {
                            surf::RUNOFF
                        }
                    }
                    Trap::Asphalt => surf::RUNOFF,
                    _ => surf::GRAVEL,
                }
            } else {
                surf::GRASS
            };
            if m.trap == Trap::Sand {
                t[i] = surf::SAND;
            }
            if m.trap == Trap::Grass {
                t[i] = surf::GRASS;
            }
            let mut d = 3.0;
            while d < r + 4.0 {
                let q = sg * (wi + d);
                let x = at32(&self.px, i) + at32(&self.tz, i) * q;
                let z = at32(&self.pz, i) - at32(&self.tx, i) * q;
                if self.near(cells, x, z, i, at32(&self.py, i)) < d + 5.0 {
                    r = jsmath::min(r, jsmath::max(2.2, d - 3.0));
                    break;
                }
                d += 2.5;
            }
            for c in &self.cross {
                for j in [c.a, c.b] {
                    let steps = i.abs_diff(j);
                    let ds = steps.min(n - steps) as f64 * self.ds;
                    if ds < 46.0 {
                        r = jsmath::min(r, 2.2 + 12.0 * smooth(20.0, 46.0, ds));
                    }
                }
            }
            // 메인 직선: 피트월 쪽은 가깝게
            let s0 = self.s_signed(i);
            let p = self.pit;
            if sg == p.side {
                let pw =
                    smooth(p.a - 70.0, p.a - 25.0, s0) * (1.0 - smooth(p.b + 25.0, p.b + 70.0, s0));
                if pw > 0.0 {
                    r = r * (1.0 - pw) + p.off1 * pw;
                    t[i] = surf::RUNOFF;
                }
            } else if s0.abs() < 230.0 {
                r = jsmath::min(r, 6.0 + 8.0 * smooth(180.0, 230.0, s0.abs()));
            }
            b[i] = r;
        }
        let o = gauss(&extremum(&b, 5.0, jsmath::min), 4.0);
        let out = o
            .iter()
            .enumerate()
            .map(|(i, &r)| (jsmath::max(1.9, r) + at32(w, i)) as f32)
            .collect();
        (out, t)
    }

    /// 입체교차 찾기.
    fn find_cross(&mut self, cells: &Cells) {
        self.cross = Vec::new();
        let n = self.n;
        for i in 0..n {
            let q = self.cell(at32(&self.px, i), at32(&self.pz, i));
            let Some(list) = cells.get(&q) else {
                continue;
            };
            for &j in list {
                if j <= i || ((j - i).min(n - j + i) as f64) * self.ds < 200.0 {
                    continue;
                }
                let d = hypot(
                    at32(&self.px, i) - at32(&self.px, j),
                    at32(&self.pz, i) - at32(&self.pz, j),
                );
                if d < 3.0 && (at32(&self.py, i) - at32(&self.py, j)).abs() > 3.0 {
                    let c = Cross {
                        a: i,
                        b: j,
                        d,
                        up: 0,
                        lo: 0,
                        gap: 0.0,
                    };
                    match self.cross.first() {
                        None => self.cross.push(c),
                        Some(first) if d < first.d => self.cross[0] = c,
                        Some(_) => {}
                    }
                }
            }
        }
        for c in &mut self.cross {
            c.up = if at32(&self.py, c.a) > at32(&self.py, c.b) {
                c.a
            } else {
                c.b
            };
            c.lo = if c.up == c.a { c.b } else { c.a };
            c.gap = at32(&self.py, c.up) - at32(&self.py, c.lo);
        }
    }

    fn cross_zone(&self, j: usize, i: usize) -> bool {
        self.cross.iter().any(|c| {
            let close = |k: usize| {
                [c.a, c.b]
                    .iter()
                    .any(|&q| q.abs_diff(k) as f64 * self.ds < 90.0)
            };
            close(j) && close(i)
        })
    }

    /// `i`번 샘플의 방호벽이 열려 있는지.
    pub fn open_at(&self, left: bool, i: usize) -> bool {
        self.gate.is_some_and(|g| {
            let d = g.at.abs_diff(i);
            g.left == left && d.min(self.n - d) <= g.half
        })
    }

    /// 서킷 전체를 평행 이동한다.
    pub(crate) fn shift(&mut self, by: [f64; 3]) {
        let add = |a: &mut Vec<f32>, d: f64| {
            for v in a {
                *v = (f64::from(*v) + d) as f32;
            }
        };
        add(&mut self.px, by[0]);
        add(&mut self.lx, by[0]);
        add(&mut self.pz, by[2]);
        add(&mut self.lz, by[2]);
        add(&mut self.py, by[1]);
        if let Some(a) = &mut self.py0 {
            add(a, by[1]);
        }
    }

    /// 출발선 기준 부호 있는 s (`S0`): 뒤쪽 절반은 음수.
    #[inline]
    pub fn s_signed(&self, i: usize) -> f64 {
        let s = at32(&self.s, i);
        if s > self.len / 2.0 {
            s - self.len
        } else {
            s
        }
    }

    /// 월드 좌표를 서킷 좌표로 (`i`, `f`, `d`, `ax`, `az`). `hint`부터 최대 400
    /// 샘플을 걷는다.
    pub fn locate(&self, x: f64, z: f64, hint: usize, o: &mut Loc) {
        let n = self.n;
        let mut i = hint;
        let (mut t0, mut t1) = (0.0, 0.0);
        for _ in 0..400 {
            let j = if i + 1 == n { 0 } else { i + 1 };
            t0 = (x - at32(&self.px, i)) * at32(&self.tx, i)
                + (z - at32(&self.pz, i)) * at32(&self.tz, i);
            t1 = (x - at32(&self.px, j)) * at32(&self.tx, j)
                + (z - at32(&self.pz, j)) * at32(&self.tz, j);
            if t0 < 0.0 {
                if t1 > 0.0 {
                    break;
                }
                i = if i == 0 { n - 1 } else { i - 1 };
            } else if t1 > 0.0 {
                i = j;
            } else {
                break;
            }
        }
        let j = if i + 1 == n { 0 } else { i + 1 };
        let f = clamp(t0 / (t0 - t1 + 1e-9), 0.0, 1.0);
        let cx = self.lerp_from(&self.px, i, j, f);
        let cz = self.lerp_from(&self.pz, i, j, f);
        let ax = self.lerp_from(&self.tx, i, j, f);
        let az = self.lerp_from(&self.tz, i, j, f);
        o.i = i;
        o.f = f;
        o.d = (x - cx) * az - (z - cz) * ax;
        o.ax = ax;
        o.az = az;
    }

    #[inline]
    fn lerp_from(&self, a: &[f32], i: usize, j: usize, f: f64) -> f64 {
        at32(a, i) + (at32(a, j) - at32(a, i)) * f
    }

    /// `i`, `f`, `d`, `ax`, `az`에서 높이, 노면, 기울기, 법선을 채운다.
    pub fn surface(&self, o: &mut Loc) {
        let (i, f, d) = (o.i, o.f, o.d);
        let j = if i + 1 == self.n { 0 } else { i + 1 };
        let ds = at32(&self.seg, i);
        let left = d > 0.0;
        let (y0, y1) = (at32(&self.py, i), at32(&self.py, j));
        let (m0, m1) = (at32(&self.slope, i) * ds, at32(&self.slope, j) * ds);
        let f2 = f * f;
        let f3 = f2 * f;
        let mut h = (2.0 * f3 - 3.0 * f2 + 1.0) * y0
            + (f3 - 2.0 * f2 + f) * m0
            + (3.0 * f2 - 2.0 * f3) * y1
            + (f3 - f2) * m1;
        let sl = ((6.0 * f2 - 6.0 * f) * (y0 - y1)
            + (3.0 * f2 - 4.0 * f + 1.0) * m0
            + (3.0 * f2 - 2.0 * f) * m1)
            / ds;
        let bk = self.lerp_from(&self.bank, i, j, f);
        let wa = if left { &self.wl } else { &self.wr };
        let w = self.lerp_from(wa, i, j, f);
        let e = (if left { d } else { -d }) - w;
        let mut sd = bk;
        let mut sf = surf::ROAD;
        let mut rg = 0.0;
        if self.dirt != 0.0 {
            let s = at32(&self.s, i) + f * ds;
            let (rh, slope) = self.rough(s, d);
            h += rh;
            rg = slope;
            if e <= 0.0 {
                sf = self.rs.as_ref().map_or(surf::ROAD, |rs| rs[i]);
            }
        }
        if e <= 0.0 {
            h += bk * d;
        } else {
            let k = if left { &self.kerb_l } else { &self.kerb_r };
            let kb = self.lerp_from(k, i, j, f);
            let edge = if left { w } else { -w };
            h += bk * edge;
            let b2 = bk * 0.35 - (if left { 0.012 } else { -0.012 });
            h += b2 * (d - edge);
            sd = b2;
            if kb > 0.05 && e < 1.5 {
                let p = if e < 0.9 {
                    e / 0.9
                } else {
                    1.0 - smooth(1.15, 1.5, e)
                };
                h += kb * (0.055 * p + 0.012 * sin((at32(&self.s, i) + f * ds) * 6.9) * p);
                sf = surf::KERB;
            } else {
                sf = if kb > 0.05 && e < 2.6 {
                    surf::RUNOFF
                } else if e < 0.7 {
                    surf::GRASS
                } else if left {
                    self.tl[i]
                } else {
                    self.tr[i]
                };
            }
            let s0 = self.s_signed(i);
            let p = self.pit;
            if sf == surf::GRASS
                && e > 0.7
                && left == (p.side > 0.0)
                && s0 > p.a - 60.0
                && s0 < p.b + 60.0
            {
                sf = surf::RUNOFF;
            }
            if sf == surf::GRAVEL && e < 3.0 {
                sf = surf::GRASS;
            }
            if sf == surf::GRAVEL {
                h -= 0.05 * smooth(3.0, 5.0, e);
            }
        }
        o.h = h;
        o.surf = sf;
        o.e = e;
        o.sl = sl + rg;
        o.sd = sd;
        // 법선: 접선 T=(ax,sl,az), 좌측 L=(az,sd,-ax) → n = T×...
        let s_l = o.sl;
        let nx = -s_l * o.ax - sd * o.az;
        let nz = -s_l * o.az + sd * o.ax;
        let il = 1.0 / (nx * nx + 1.0 + nz * nz).sqrt();
        o.nx = nx * il;
        o.ny = il;
        o.nz = nz * il;
    }

    /// (실수 인덱스, 횡오프셋)을 월드로. `x`, `y`, `z`까지 채운 새 [`Loc`].
    pub fn at(&self, fi: f64, d: f64) -> Loc {
        let mut o = Loc::default();
        self.at_into(fi, d, &mut o);
        o
    }

    /// [`Track::at`]을 기존 [`Loc`]에 쓴다.
    pub fn at_into(&self, fi: f64, d: f64, o: &mut Loc) {
        let n = self.n as f64;
        let fi = ((fi % n) + n) % n;
        let i = fi.floor() as usize;
        let f = fi - fi.floor();
        let j = (i + 1) % self.n;
        let mut ax = self.lerp_from(&self.tx, i, j, f);
        let mut az = self.lerp_from(&self.tz, i, j, f);
        let l = hypot(ax, az);
        ax /= l;
        az /= l;
        o.i = i;
        o.f = f;
        o.d = d;
        o.ax = ax;
        o.az = az;
        self.surface(o);
        o.x = self.lerp_from(&self.px, i, j, f) + az * d;
        o.z = self.lerp_from(&self.pz, i, j, f) - ax * d;
        o.y = o.h;
    }

    /// 길이 `n` 배열의 주기 선형 보간 (`lerp`).
    #[inline]
    pub fn lerp(&self, a: &[f32], i: usize, f: f64) -> f64 {
        let j = if i + 1 == self.n { 0 } else { i + 1 };
        self.lerp_from(a, i, j, f)
    }

    /// 가장 가까운 샘플 (O(n)).
    pub fn nearest_index(&self, x: f64, z: f64) -> usize {
        let (mut b, mut m) = (0, 1e18);
        for i in 0..self.n {
            let (dx, dz) = (at32(&self.px, i) - x, at32(&self.pz, i) - z);
            let d = dx * dx + dz * dz;
            if d < m {
                m = d;
                b = i;
            }
        }
        b
    }
}
