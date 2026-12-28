//! 랩 시뮬레이션(준정상 상태)과 AI 드라이버 (`ai.js`).
//!
//! 원본의 전역 접지력 단계는 [`Grip`] 인자로 받는다. `T.zone` 캐시는 [`Driver`]가
//! 생성할 때 따로 만들어 가진다.
//!
//! [`Driver::update`]는 1/125 s마다 [`Car::control`] 앞에서 부른다. 원본이 차 객체에
//! 두던 `halt`, `haltD`는 [`Driver`]의 필드다. 운전 중 메모리 할당은 없다
//! (장애물 목록이 처음 늘어날 때만 빼고).

use crate::jsmath::{atan, atan2, clamp, max, min, or, round, sign, sin, smooth};
use crate::physics::{brk_k, lat_k, mgu_limit, mu_load, road_mu, Car, DriverKind, Loc, G, MUX};
use crate::physics::{MUY, RHO};
use crate::track::Track;
use crate::vehicles::{Grip, Shape, Spec, SpecPatch, TyreId, VehicleDef, VehicleId, SPEC};

/// 예측 구간 수 (`M`).
const M: usize = 44;
/// 예측 시간 간격 (s).
const H: f64 = 0.1;
/// 장애물 하나가 가질 수 있는 예측 위치 수: 처음 6개와 그 뒤 4개마다 하나.
const PTS: usize = 16;

#[inline]
fn at(a: &[f32], i: usize) -> f64 {
    f64::from(a[i])
}

/// `x || d` (없을 수 있는 속성).
#[inline]
fn opt(x: Option<f64>, d: f64) -> f64 {
    or(x.unwrap_or(f64::NAN), d)
}

#[inline]
fn truthy(x: f64) -> bool {
    x != 0.0 && !x.is_nan()
}

/// [`lap_sim`]의 결과.
#[derive(Debug, Clone, PartialEq)]
pub struct LapSim {
    /// 샘플별 속도 (m/s).
    pub v: Vec<f32>,
    /// 랩 타임 (s).
    pub time: f64,
    /// km/h.
    pub vmax: f64,
    /// km/h.
    pub vmin: f64,
}

/// 레이싱 라인 위 한계 속도 계산 (`lapSim`). `use_`는 그립 사용률.
pub fn lap_sim(t: &Track, spec: &Spec, tyre: TyreId, use_: f64, gp: &Grip) -> LapSim {
    let s = spec;
    let n = t.n;
    let m = s.mass;
    let cheat = truthy(s.cheat);
    let mu0 = s.grip * tyre.compound().mu * use_ * 0.955 * opt(s.gk, 1.0) * opt(s.sim_k, 1.0);
    let ds = &t.lds;
    let vmax = if cheat {
        330.0
    } else {
        opt(s.vmx, if opt(s.tq, 0.0) != 0.0 { 176.0 } else { 125.0 })
    };
    let dc = if opt(s.df_max, 0.0) != 0.0 {
        opt(s.sim_df, s.df_max.unwrap_or(0.0)) * m * G
    } else {
        1e12
    };
    let pa = opt(s.pa, 0.0);
    let pb = opt(s.pb, 0.0);
    let my = MUY * min(lat_k(s, gp), opt(s.sim_l, 9.0));
    let bk_ = brk_k(s, gp);
    let rm_v = t.rs.as_ref().map(|rs| road_mu(rs, s.off));
    let rm = |i: usize| rm_v.as_ref().map_or(1.0, |r| at(r, i));
    let kv = if truthy(t.dirt) { 0.4 } else { 1.0 };
    let ml = |nn: f64| {
        if cheat {
            mu_load(nn / 24.0)
        } else {
            mu_load(nn / 4.0)
        }
    };
    let straight = zones(t);

    let cap = |i: usize| -> f64 {
        let lk = at(&t.lk, i);
        let k = lk.abs();
        let bk = -sign(lk) * at(&t.bank, i);
        let (mut lo, mut hi) = (8.0, vmax);
        let ok = |u: f64| {
            let q = 0.5 * RHO * u * u;
            let nn = max(
                0.0,
                m * (G + u * u * at(&t.lkv, i) * kv + u * u * k * bk)
                    + min(
                        dc,
                        q * s.cla * (1.0 - 0.5 * s.active_aero * at(&straight, i)),
                    ),
            );
            m * (u * u * k - G * bk) <= nn * mu0 * rm(i) * my * ml(nn)
        };
        if ok(hi) {
            return hi;
        }
        for _ in 0..18 {
            let c = (lo + hi) / 2.0;
            if ok(c) {
                lo = c;
            } else {
                hi = c;
            }
        }
        lo
    };
    let mut v = vec![0.0_f32; n];
    let mut im = 0;
    for i in 0..n {
        v[i] = cap(i) as f32;
        if let Some(vc) = &t.vcap {
            v[i] = min(
                at(&v, i),
                at(vc, i) * if opt(s.off, 0.0) != 0.0 { 1.0 } else { 0.8 },
            ) as f32;
        }
        if v[i] < v[im] {
            im = i;
        }
    }
    let env = |i: usize, u: f64| -> (f64, f64, f64) {
        let q = 0.5 * RHO * u * u;
        let k = at(&t.lk, i).abs();
        let nn = max(
            500.0,
            m * (G + u * u * at(&t.lkv, i) * kv)
                + min(
                    dc,
                    q * s.cla * (1.0 - 0.5 * s.active_aero * at(&straight, i)),
                ),
        );
        let mu = mu0 * rm(i) * ml(nn);
        let ay = m * u * u * k / (nn * mu * my);
        (
            nn * mu * MUX * opt(s.mx, 1.0),
            max(0.0, 1.0 - min(1.0, ay * ay)).sqrt(),
            q,
        )
    };
    let split = clamp(s.mgu / 350.0, 0.3, 3.0);
    // 가속
    for _ in 0..2 {
        for j in 0..n {
            let i = (im + j) % n;
            let b = (i + 1) % n;
            let u = at(&v, i);
            let (f, el, q) = env(i, u);
            let kmh = u * 3.6;
            let dep = if cheat {
                1.0
            } else {
                mgu_limit(kmh, false)
                    * clamp(1.05 - max(0.0, kmh - 175.0) / 215.0 * split, 0.12, 1.0)
            };
            let p = (s.ice * opt(s.eff, 0.955) + s.mgu * dep) * 1000.0;
            let rear = if truthy(s.awd) {
                0.98
            } else {
                opt(s.traction, 0.56 + 0.1 * el)
            };
            let a = (min(p / max(u, 9.0), f * rear * el * 0.97)
                - q * s.cda * (1.0 - 0.37 * s.active_aero * at(&straight, i)))
                / m
                - G * at(&t.slope, i)
                - 0.13
                + pa * opt(s.pa_k, 0.36);
            let nv = max(36.0, u * u + 2.0 * a * at(ds, i)).sqrt();
            if nv < at(&v, b) {
                v[b] = nv as f32;
            }
        }
    }
    // 제동
    for _ in 0..2 {
        for j in 0..n {
            let i = (im + n * 2 - j) % n;
            let a0 = (i + n - 1) % n;
            let u = at(&v, i);
            let (f, el, q) = env(i, u);
            let lim = 30500.0
                * s.brake
                * max(1.0, s.grip)
                * (if cheat { 2.0 } else { 1.0 })
                * clamp(
                    0.62 + q * s.cla / (m * G) * 0.44,
                    0.62,
                    if cheat { 6.0 } else { 1.3 },
                );
            let a = (min(f * 0.86, lim) * bk_ * el * (0.8 + 0.2 * el) + q * s.cda) / m
                + G * at(&t.slope, i)
                + pb * 0.8;
            let nv = (u * u + 2.0 * max(2.0, a) * at(ds, a0)).sqrt();
            if nv < at(&v, a0) {
                v[a0] = nv as f32;
            }
        }
    }
    let (mut time, mut mx, mut mn) = (0.0, 0.0, 1e9);
    for i in 0..n {
        time += at(ds, i) / max(4.0, (at(&v, i) + at(&v, (i + 1) % n)) / 2.0);
        mx = max(mx, at(&v, i));
        mn = min(mn, at(&v, i));
    }
    LapSim {
        v,
        time,
        vmax: mx * 3.6,
        vmin: mn * 3.6,
    }
}

/// 스트레이트 모드(액티브 에어로 개방) 구간 (`zones`). 1이면 개방.
pub fn zones(t: &Track) -> Vec<f32> {
    let n = t.n;
    let mut z = vec![0.0_f32; n];
    let ok = |i: usize| at(&t.lk, i % n).abs() < 1.0 / 900.0;
    let mut i = 0;
    while i < n && ok(i) {
        i += 1;
    }
    let st = i;
    let mut c = 0;
    while c < n {
        let a = (st + c) % n;
        if !ok(a) {
            c += 1;
            continue;
        }
        let mut l = 0;
        while c + l < n && ok(a + l) {
            l += 1;
        }
        if l as f64 * t.ds > 330.0 {
            let mut q = round(25.0 / t.ds) as i64;
            let end = l as i64 - round(20.0 / t.ds) as i64;
            while q < end {
                z[(a + q as usize) % n] = 1.0;
                q += 1;
            }
        }
        c += l;
    }
    z
}

/// [`spec_sheet`]의 결과.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpecSheet {
    /// 0-100 km/h (s). 도달하지 못하면 0.
    pub t100: f64,
    pub t200: f64,
    pub t300: f64,
    /// 최고속 (km/h).
    pub top: f64,
    pub g150: f64,
    pub g250: f64,
    pub b300: f64,
    /// 톤당 마력.
    pub pw: f64,
}

/// 0-100, 0-200, 최고속, 횡G 등 요약 수치 (`specSheet`).
pub fn spec_sheet(spec: &SpecPatch, d: Option<&VehicleDef>, gp: &Grip) -> SpecSheet {
    let mut s = SPEC;
    if let Some(d) = d {
        s.apply(&d.spec);
    }
    s.apply(spec);
    let m = s.mass;
    let cheat = truthy(s.cheat);
    let _ = d.map(|d| d.shape == Shape::Ev); // 원본의 `ev`는 쓰이지 않는다
    let vl = match d.and_then(|d| d.vlim) {
        Some(x) if x != 0.0 => x / 3.6,
        _ => 999.0,
    };
    let (mut v, mut t, mut t100, mut t200, mut t300) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let dt = 0.005;
    let pk = if opt(s.pa, 0.0) != 0.0 {
        s.ice / d.and_then(|d| d.spec.ice).unwrap_or(f64::NAN)
    } else {
        0.0
    };
    if truthy(pk) {
        v = 27.78;
        t100 = max(0.005, 0.0097 / pk);
        t = t100;
    }
    let mu = s.grip * 0.955 * opt(s.gk, 1.0);
    let sh = match d {
        Some(d) if d.gears[8] != d.gears[1] => 0.93,
        _ => 1.0,
    };
    let load = |nn: f64| mu_load(nn / if cheat { 24.0 } else { 4.0 });
    while t < 90.0 {
        let q = 0.5 * RHO * v * v;
        let nn = m * G + q * s.cla * (1.0 - 0.5 * s.active_aero);
        let k = v * 3.6;
        let p = (s.ice * opt(s.eff, 0.955) + s.mgu * if cheat { 1.0 } else { mgu_limit(k, false) })
            * 1000.0
            * sh;
        let extra = if truthy(pk) {
            let r = v / s.vmx.unwrap_or(f64::NAN);
            opt(s.pa, 0.0) * pk * (1.0 - 0.35 * (r * r)) + q * s.cda / m
        } else {
            0.0
        };
        let a = (min(
            p / max(v, 9.0),
            nn * (if truthy(s.awd) {
                0.84
            } else {
                opt(s.traction, 0.64)
            }) * mu
                * MUX
                * opt(s.mx, 1.0)
                * load(nn)
                * 0.97,
        ) - q * s.cda * (1.0 - 0.37 * s.active_aero))
            / m
            - 0.13
            + extra;
        if a < 0.02 || v > vl {
            break;
        }
        v += a * dt;
        t += dt;
        if t100 == 0.0 && v * 3.6 >= 100.0 {
            t100 = t;
        }
        if t200 == 0.0 && v * 3.6 >= 200.0 {
            t200 = t;
        }
        if t300 == 0.0 && v * 3.6 >= 300.0 {
            t300 = t;
        }
    }
    let g = |u: f64| {
        let q = 0.5 * RHO * u * u;
        let nn = m * G + q * s.cla;
        nn * mu * MUY * lat_k(&s, gp) * load(nn) / m / G
    };
    let b = |u: f64| {
        let q = 0.5 * RHO * u * u;
        let nn = m * G + q * s.cla;
        let lim = 30500.0
            * s.brake
            * max(1.0, s.grip)
            * (if cheat { 2.0 } else { 1.0 })
            * clamp(
                0.62 + q * s.cla / (m * G) * 0.44,
                0.62,
                if cheat { 6.0 } else { 1.3 },
            );
        (min(nn * mu * MUX * opt(s.mx, 1.0) * load(nn) * 0.94, lim) * brk_k(&s, gp) + q * s.cda)
            / m
            / G
    };
    SpecSheet {
        t100,
        t200,
        t300,
        top: min(
            v * 3.6,
            match d {
                Some(d) => d.gears[8] * s.final_drive * d.red / 1000.0 * 1.02,
                None => 28.0 * s.final_drive * 12.95,
            },
        ),
        g150: g(150.0 / 3.6),
        g250: g(250.0 / 3.6),
        b300: b(300.0 / 3.6),
        pw: (s.ice + s.mgu) * 1.3596 / m * 1000.0,
    }
}

/// 보행자 장애물 (원본 `world.pedObs()`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PedObstacle {
    /// 원본 `ped.go`.
    pub loc: Loc,
    pub p: [f64; 3],
}

/// 드라이버가 보는 장애물 하나. 원본의 `cars` 배열 항목이다.
///
/// 운전하는 차 자신은 넣지 않는다 (`Vec`을 `split_at_mut`으로 나눠 앞뒤를 잇는다).
/// 순서는 원본 배열 순서를 지키고 보행자는 맨 뒤에 둔다.
#[derive(Debug, Clone, Copy)]
pub enum Obstacle<'a> {
    Car(&'a Car),
    Ped(PedObstacle),
}

impl<'a> From<&'a Car> for Obstacle<'a> {
    fn from(c: &'a Car) -> Self {
        Obstacle::Car(c)
    }
}

impl Obstacle<'_> {
    fn p(&self) -> [f64; 3] {
        match self {
            Obstacle::Car(c) => c.p,
            Obstacle::Ped(p) => p.p,
        }
    }

    fn v_f(&self) -> f64 {
        match self {
            Obstacle::Car(c) => c.v_f,
            Obstacle::Ped(_) => 0.0,
        }
    }

    /// `o.d ? o.d.hl : .5`, 같은 식의 `hw`.
    fn size(&self) -> (f64, f64) {
        match self {
            Obstacle::Car(c) => (c.d.hl, c.d.hw),
            Obstacle::Ped(_) => (0.5, 0.5),
        }
    }
}

/// [`Driver::new`]의 선택 값. `None`이면 원본 기본값이다.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DriverOpts {
    /// 기본 0.97.
    pub skill: Option<f64>,
    /// 기본 1. 계획 시점과 조향 흔들림을 차마다 다르게 한다.
    pub seed: Option<f64>,
    /// 원본 `use`. 기본 0.955.
    pub use_: Option<f64>,
}

/// AI가 타이어 온도와 마모를 보고 목표 속도를 줄이는 정도. 온도 폭과 상한은 차의
/// [Car::tyre_model]을 함께 쓴다. 기본값은 원본과 같다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AiTyreModel {
    /// F1: 가장 많이 닳은 바퀴의 마모 1당 줄이는 비율.
    pub f1_wear: f64,
    /// 그 밖의 차: 마모 1당 줄이는 비율.
    pub wear: f64,
    /// 그 밖의 차: 온도 손실(폭 단위 제곱) 1당 줄이는 비율.
    pub temp: f64,
    /// 그 밖의 차에 늘 곱하는 값.
    pub base: f64,
}

impl Default for AiTyreModel {
    fn default() -> Self {
        AiTyreModel {
            f1_wear: 0.06,
            wear: 0.08,
            temp: 0.045,
            base: 0.993,
        }
    }
}

/// 계획 중에 살펴보는 상대 하나 (원본 `ox`).
#[derive(Debug, Clone, Copy)]
struct Threat {
    wild: bool,
    g: f64,
    va: f64,
    w2: f64,
    l2: f64,
    now: bool,
    p: [f64; 3],
    hl: f64,
    hw: f64,
    /// `(m, 횡오프셋)`
    pts: [(u8, f64); PTS],
    len: usize,
}

/// 내 주행 예측 (원본의 `Float32Array` 여섯 개).
#[derive(Debug, Clone)]
struct Scratch {
    s: [f32; M],
    line: [f32; M],
    wl: [f32; M],
    wr: [f32; M],
    bl: [f32; M],
    br: [f32; M],
}

#[derive(Debug, Clone, Copy)]
struct Choice {
    q: f64,
    j: f64,
    /// 가장 가까운 충돌 상대의 `threats` 번호.
    bad: Option<usize>,
    ext: f64,
}

/// AI 드라이버 (`class Driver`). 차 상태는 [`Car`]에 두고 여기에는 운전 상태만 둔다.
/// 만든 차와 트랙에만 쓴다.
#[derive(Debug, Clone)]
pub struct Driver {
    pub skill: f64,
    pub seed: f64,
    /// 속도 프로파일. 자율주행은 바꿔 끼운다.
    pub prof: Vec<f32>,
    /// 레이싱 라인에서 비켜난 거리 (+ 왼쪽).
    pub off: f64,
    pub off_v: f64,
    /// 지금 목표 속도 (원본 `vT`).
    pub v_t: f64,
    pub stuck: f64,
    pub t: f64,
    /// 비켜 가려는 횡오프셋.
    pub want: f64,
    /// 교통 상황에 따른 속도 제한.
    pub lim: f64,
    /// 도로 밖으로 더 나갈 수 있는 폭.
    pub ext: f64,
    pub jam: f64,
    /// 월드가 정하는 속도 제한.
    pub limit: f64,
    pub urge: bool,
    pub close: bool,
    pub wt: f64,
    /// 다음 계획까지 남은 호출 수.
    pub pk: Option<f64>,
    /// 후진 남은 시간.
    pub rev: f64,
    pub tried: u32,
    /// 리타이어해 비켜설 쪽 (+1 왼쪽, -1 오른쪽, 0 아님).
    pub retire: f64,
    /// 원본 `car.halt`. 0이 아니면 세우는 중이다. 줄이는 것은 월드가 한다.
    pub halt: u32,
    /// 원본 `car.haltD`: 세울 횡위치.
    pub halt_d: Option<f64>,
    pub tyre_model: AiTyreModel,
    /// 웜업 바퀴의 지그재그: 목표 횡위치에 더하는 값 (m).
    pub weave: f64,
    zone: Vec<f32>,
    scratch: Box<Scratch>,
    threats: Vec<Threat>,
}

impl Driver {
    /// `new Driver(car, T, o)`
    pub fn new(car: &Car, t: &Track, o: DriverOpts, gp: &Grip) -> Driver {
        let skill = o.skill.unwrap_or(0.97);
        let use_ = skill * o.use_.unwrap_or(0.955) * opt(car.spec.ai_use, 1.0);
        Driver {
            skill,
            seed: o.seed.unwrap_or(1.0),
            prof: lap_sim(t, &car.spec, car.tyre, use_, gp).v,
            off: 0.0,
            off_v: 0.0,
            v_t: 0.0,
            stuck: 0.0,
            t: 0.0,
            want: 0.0,
            lim: 1e9,
            ext: 0.0,
            jam: 0.0,
            limit: 1e9,
            urge: false,
            close: false,
            wt: 0.0,
            pk: None,
            rev: 0.0,
            tried: 0,
            retire: 0.0,
            halt: 0,
            halt_d: None,
            tyre_model: AiTyreModel::default(),
            weave: 0.0,
            zone: zones(t),
            scratch: Box::new(Scratch {
                s: [0.0; M],
                line: [0.0; M],
                wl: [0.0; M],
                wr: [0.0; M],
                bl: [0.0; M],
                br: [0.0; M],
            }),
            threats: Vec::with_capacity(32),
        }
    }

    /// 앞쪽 라인 좌표: `(x, z, 샘플)`.
    pub fn target(&self, t: &Track, i: usize, f: f64, dist: f64, off: f64) -> (f64, f64, usize) {
        let next = |j: usize| if j + 1 == t.n { 0 } else { j + 1 };
        let mut j = i;
        let mut d = dist + f * at(&t.lds, i);
        while d > at(&t.lds, j) {
            d -= at(&t.lds, j);
            j = next(j);
        }
        let b = next(j);
        let g = d / at(&t.lds, j);
        let l = clamp(
            at(&t.line, j) + (at(&t.line, b) - at(&t.line, j)) * g + off,
            -min(at(&t.wr, j) - 1.05 + self.ext, at(&t.br, j) - 1.7),
            min(at(&t.wl, j) - 1.05 + self.ext, at(&t.bl, j) - 1.7),
        );
        let cx = at(&t.px, j) + (at(&t.px, b) - at(&t.px, j)) * g;
        let cz = at(&t.pz, j) + (at(&t.pz, b) - at(&t.pz, j)) * g;
        (cx + at(&t.tz, j) * l, cz - at(&t.tx, j) * l, j)
    }

    /// 몇 초 앞까지 서로의 위치를 예측해 비켜 갈 길을 고른다. `v`는 내 전진 속도.
    pub fn plan<'a, I>(&mut self, c: &Car, t: &Track, cars: I, v: f64)
    where
        I: Iterator<Item = Obstacle<'a>>,
    {
        let mut threats = std::mem::take(&mut self.threats);
        threats.clear();
        self.plan_with(c, t, cars, v, &mut threats);
        self.threats = threats;
    }

    fn plan_with<'a, I>(&mut self, c: &Car, t: &Track, cars: I, v: f64, threats: &mut Vec<Threat>)
    where
        I: Iterator<Item = Obstacle<'a>>,
    {
        let n = t.n;
        let ds = t.ds;
        let i = c.loc.i;
        let f = or(c.loc.f, 0.0);
        let f1 = c.kind == VehicleId::F1;
        let my = c.loc.d;
        let line = at(&t.line, i);
        let off0 = self.off;
        let ab = (if f1 {
            17.0
        } else {
            7.6 + 6.0 * max(0.0, or(c.spec.grip, 1.0) - 0.7) / 0.3
        }) * if c.damage > 0.5 { 0.8 } else { 1.0 };
        let ab = if c.road_grip < 1.0 {
            ab * c.road_grip
        } else {
            ab
        };
        let push = if c.fsd != 0 { c.push } else { None };
        let fs = if push.is_some() {
            1.0 + 0.4 * (c.spec.grip - 1.0)
        } else {
            1.0
        };
        let acc = match push {
            _ if f1 => 13.0,
            Some(p) if fs > 1.0 => p.a * 0.5,
            _ => 5.0,
        };
        let wrap = |k: i64| k.rem_euclid(n as i64) as usize;
        let (mut sp, mut vp, mut bend) = (0.0, v, 0.0);
        let sc = &mut *self.scratch;
        #[allow(clippy::needless_range_loop)]
        for m in 0..M {
            let k = wrap(i as i64 + round(sp / ds) as i64);
            let p = at(&self.prof, k);
            vp = clamp(
                p,
                vp - ab * 1.2 * H,
                vp + acc * H * max(0.1, 1.0 - vp / 105.0),
            );
            sc.s[m] = sp as f32;
            sc.line[m] = t.line[k];
            sc.wl[m] = t.wl[k];
            sc.wr[m] = t.wr[k];
            sc.bl[m] = (at(&t.bl, k) - 1.7) as f32;
            sc.br[m] = (at(&t.br, k) - 1.7) as f32;
            if m < 18 {
                bend = max(bend, at(&t.lk, k).abs());
            }
            sp += vp * H;
        }
        let mut slow = false;
        let mut wild_g = 1e9;
        self.close = false;
        let edge = if my > 0.0 { at(&t.wl, i) } else { at(&t.wr, i) };
        let out = my.abs() - edge;
        let mut wait = false;
        for o in cars {
            let oloc = match o {
                Obstacle::Car(o) => {
                    if std::ptr::eq(o, c) || o.towed || o.air != 0 {
                        continue;
                    }
                    o.loc
                }
                Obstacle::Ped(p) => p.loc,
            };
            let mut di = oloc.i as f64 - i as f64;
            if di > n as f64 / 2.0 {
                di -= n as f64;
            }
            if di < -(n as f64) / 2.0 {
                di += n as f64;
            }
            let g0 = di * ds + (or(oloc.f, 0.0) - f) * ds;
            if g0 > 40.0 + v * 4.6 || g0 < -34.0 {
                continue;
            }
            let dl = oloc.d - my;
            if dl.abs() > 24.0 {
                continue;
            }
            let k0 = oloc.i;
            let (tx, tz) = (at(&t.tx, k0), at(&t.tz, k0));
            let (hw, hl);
            let (mut va, mut vl, mut wild) = (0.0, 0.0, false);
            let (mut human, mut ped) = (true, false);
            match o {
                Obstacle::Car(o) => {
                    let s = min(1.0, (o.r[2] * tz - o.r[8] * tx).abs());
                    let q = (1.0 - s * s).sqrt();
                    let len = o.d.hl + if o.kind == VehicleId::F1 { 0.35 } else { 0.0 };
                    hw = o.d.hw * q + len * s;
                    hl = len * q + o.d.hw * s;
                    va = o.v[0] * tx + o.v[2] * tz;
                    vl = o.v[0] * tz - o.v[2] * tx;
                    let edge = if o.loc.d > 0.0 {
                        at(&t.wl, k0)
                    } else {
                        at(&t.wr, k0)
                    };
                    wild = !o.parked
                        && !o.kin
                        && (s > 0.28 || o.loc.d.abs() > edge + 0.3 || va < 4.0 && v > 14.0)
                        && va < at(&self.prof, k0) * 0.75;
                    human = o.driver != DriverKind::Ai && !o.parked;
                }
                Obstacle::Ped(_) => {
                    hw = 0.7;
                    hl = 0.7;
                    ped = true;
                }
            }
            let w2 = hw
                + c.d.hw
                + if ped {
                    0.7
                } else if human && va > 3.0 {
                    0.42
                } else if fs > 1.0 {
                    0.3
                } else {
                    0.28
                };
            let mut l2 = hl + c.d.hl + if f1 { 0.4 } else { 0.0 } + 0.7;
            if c.road_grip < 1.0 {
                // 미끄러우면 거리를 더 둔다
                l2 += (1.0 - c.road_grip) * 7.0;
            }
            if g0.abs() < 24.0 && dl.abs() < 9.0 {
                self.close = true;
            }
            if out > 0.4 && v < 17.0 && g0 < 7.0 && va > v + 5.0 && -g0 < (va - v) * 4.2 + 8.0 {
                wait = true;
            }
            if g0 < 0.0 && va < v + 1.0 && g0 < -l2 {
                continue;
            }
            if wild && g0 > 0.0 && g0 < 170.0 && dl.abs() < 16.0 {
                wild_g = min(wild_g, g0);
            }
            let mv = va > 7.0 && !wild;
            let rt = clamp(va / max(8.0, at(&self.prof, k0)), 0.0, 1.12);
            let (hl_o, hw_o) = o.size();
            let mut ox = Threat {
                wild,
                g: g0,
                va: max(0.0, va),
                w2,
                l2,
                now: dl.abs() < w2 - 0.15,
                p: o.p(),
                hl: hl_o,
                hw: hw_o,
                pts: [(0, 0.0); PTS],
                len: 0,
            };
            let (mut so, mut vo, mut hits) = (g0, va, 0u32);
            let l0 = at(&t.line, k0);
            let drift = if mv {
                (at(&t.line, (k0 + 3) % n) - at(&t.line, (k0 + n - 3) % n)) / (6.0 * ds) * va
            } else {
                0.0
            };
            let vl2 = clamp(vl - drift, -5.0, 5.0);
            #[allow(clippy::needless_range_loop)]
            for m in 0..M {
                let s_m = f64::from(sc.s[m]);
                let pad = if m != 0 {
                    min(3.0, (vo - vp).abs() * 0.04)
                } else {
                    0.0
                };
                if (so - s_m).abs() < l2 + pad {
                    hits += 1;
                    if hits < 7 || hits % 4 == 0 {
                        let k = wrap(k0 as i64 + round((so - g0) / ds) as i64);
                        let d = oloc.d
                            + if mv { (at(&t.line, k) - l0) * 0.9 } else { 0.0 }
                            + vl2 * min(m as f64 * H, if wild { 1.8 } else { 0.7 });
                        ox.pts[ox.len] = (m as u8, d);
                        ox.len += 1;
                    }
                } else if hits != 0 && so < s_m {
                    break;
                }
                if mv {
                    vo = rt * at(&self.prof, wrap(k0 as i64 + round((so - g0) / ds) as i64));
                } else {
                    vo *= 0.93;
                }
                so += vo * H;
            }
            if ox.len != 0 || ox.now && g0 > 0.0 {
                if va < 12.0 && g0 > 0.0 && ox.len != 0 {
                    slow = true;
                }
                threats.push(ox);
            }
        }
        self.lim = if wild_g < 1e9 {
            let k = (i + round(min(wild_g, 60.0) / ds) as usize) % n;
            max(
                13.0,
                at(&self.prof, k) * if wild_g < 80.0 { 0.62 } else { 0.8 },
            )
        } else {
            1e9
        };
        self.urge = false;
        self.wt = if wait {
            self.wt + 0.032
        } else {
            max(0.0, self.wt - 0.01)
        };
        // 길 밖에서는 달려오는 차를 보내고 들어간다
        if wait && self.wt < 3.5 {
            self.want = my - line;
            self.ext = max(0.0, out + 1.05);
            self.lim = min(self.lim, if out > 2.2 { 3.0 } else { 1.6 });
            self.jam = 0.0;
            return;
        }
        if threats.is_empty() {
            self.want *= 0.86;
            if self.want.abs() < 0.1 {
                self.want = 0.0;
            }
            if self.ext > 0.0 {
                self.ext = max(0.0, self.ext - 0.08);
            }
            self.jam = 0.0;
            return;
        }
        let rm = min(if f1 { 6.6 } else { 4.1 }, 0.35 + v * 0.27) * fs;
        let sc = &*self.scratch;
        let want = self.want;
        let eval = |q: f64, ext: f64| -> Choice {
            let mut j = q.abs() * (0.3 + 3.4 * min(1.0, bend * 110.0)) + (q - want).abs() * 0.85;
            let mut bad: Option<usize> = None;
            let ts = (q - off0).abs() / rm + if f1 { 0.32 } else { 0.5 };
            for (xi, x) in threats.iter().enumerate() {
                let mut w = 1.0;
                for &(m, xd) in &x.pts[..x.len] {
                    let m = usize::from(m);
                    let tm = m as f64 * H;
                    let r = if tm >= ts { 1.0 } else { tm / ts };
                    let e = r * r * (3.0 - 2.0 * r);
                    let d = clamp(
                        f64::from(sc.line[m]) + off0 + (q - off0) * e,
                        -min(f64::from(sc.wr[m]) - 1.05 + ext, f64::from(sc.br[m])),
                        min(f64::from(sc.wl[m]) - 1.05 + ext, f64::from(sc.bl[m])),
                    );
                    let cl = (d - xd).abs() - x.w2 - if x.wild { min(1.1, tm * 0.7) } else { 0.0 };
                    let z = (if x.g < 0.0 { 0.5 } else { 1.0 }) * (1.15 - tm / 5.5);
                    if cl < 0.02 {
                        j += w * z * (70.0 + 45.0 * min(2.5, -cl));
                        w *= 0.5;
                        if x.g > 0.0 && bad.is_none_or(|b| x.g < threats[b].g) {
                            bad = Some(xi);
                        }
                    } else if cl < 0.9 {
                        j += w * z * 9.0 * (0.9 - cl);
                    }
                }
            }
            Choice { q, j, bad, ext }
        };
        let mut best: Option<Choice> = None;
        let mut scan = |ext: f64| {
            for k in -15..=16 {
                // 마지막은 지금 가려던 곳
                let q = if k == 16 { want } else { f64::from(k) * 0.7 };
                let mut r = eval(q, ext);
                r.j += ext * 9.0;
                if best.is_none_or(|b| r.j < b.j) {
                    best = Some(r);
                }
            }
            best.unwrap_or(Choice {
                q: 0.0,
                j: 0.0,
                bad: None,
                ext,
            })
        };
        let mut b = scan(0.0);
        if b.bad.is_some() && fs > 1.0 && !slow {
            scan(0.7);
            scan(1.4);
            b = scan(2.2);
        }
        if let Some(bad) = b.bad {
            if slow || self.jam > 1.0 {
                let w = (i + round(min(40.0, threats[bad].g) / ds) as usize) % n;
                let room = max(at(&t.bl, w) - at(&t.wl, w), at(&t.br, w) - at(&t.wr, w));
                b = scan(min(if self.jam > 1.0 { 5.0 } else { 3.4 }, room - 1.4));
            }
        }
        self.want = b.q;
        self.ext = if b.ext > 0.0 {
            b.ext
        } else {
            max(0.0, self.ext - 0.25)
        };
        if slow {
            self.urge = true;
        }
        // 비켜 갈 수 없으면 앞차에 맞춰 감속
        for (xi, x) in threats.iter().enumerate() {
            if x.g <= 0.0 {
                continue;
            }
            let hit =
                b.bad == Some(xi) || b.bad.is_some_and(|bad| x.now && x.g < threats[bad].g + 3.0);
            let near = x.now && x.g < x.l2 + 1.2 + max(0.0, v - x.va) * 0.28;
            if !hit && !near {
                continue;
            }
            let d = x.g - x.l2 - 0.6 - v * 0.03;
            let vs = if d > 0.0 {
                (x.va * x.va + 2.0 * ab * 0.85 * d).sqrt()
            } else {
                x.va + d * 1.6
            };
            let mut floor = if d < -0.4 { 0.0 } else { 1.5 };
            // 서행 중에는 내 차 코앞이 정말 막혔는지로 판단 (나란히 선 채 서로 기다리는 정체 방지)
            if v < 10.0 {
                let r = &c.r;
                let (ex, ez) = (x.p[0] - c.p[0], x.p[2] - c.p[2]);
                let a = -(ex * r[2] + ez * r[8]);
                let w = (ex * r[0] + ez * r[6]).abs();
                if !(a > 0.0 && a < c.d.hl + x.hl + 0.8 && w < c.d.hw + x.hw + 0.15) {
                    floor = 4.5;
                } else if x.va > 1.0 {
                    floor = min(floor, x.va * 0.8);
                }
            }
            self.lim = min(self.lim, max(vs, floor));
        }
        self.jam = if v < 3.0 && self.lim < 6.0 {
            self.jam + 4.0 / 125.0
        } else {
            max(0.0, self.jam - 0.05)
        };
    }

    /// 한 틱 운전한다: `c`의 `steer`, `thr`, `brk`, `gear`, `aero_cmd`를 정한다.
    ///
    /// `cars`가 `None`이면 교통을 보지 않는다. 빈 목록(`Some`)과는 다르다.
    pub fn update<'a, I>(&mut self, c: &mut Car, t: &Track, dt: f64, cars: Option<I>)
    where
        I: Iterator<Item = Obstacle<'a>> + Clone,
    {
        let n = t.n;
        let ds = t.ds;
        let r_ = c.r;
        let i = c.loc.i;
        let f = or(c.loc.f, 0.0);
        let v = max(c.v_f, 0.0);
        let f1 = c.kind == VehicleId::F1;
        let auto = c.fsd != 0 && c.push.is_some();
        self.t += dt;
        // --- 교통 상황 ---
        if let Some(cars) = &cars {
            let pk = self.pk.unwrap_or(self.seed % 4.0) - 1.0;
            self.pk = Some(pk);
            if pk < 0.0 {
                self.pk = Some(3.0);
                self.plan(c, t, cars.clone(), v);
            }
        } else {
            self.want = 0.0;
            self.lim = 1e9;
            self.close = false;
            self.ext = 0.0;
        }
        let lim = min(self.limit, self.lim);
        let mut want = self.want;
        let line = at(&t.line, i);
        if self.halt != 0 {
            if let Some(h) = self.halt_d {
                want = h - line;
            }
        }
        if truthy(self.retire) {
            let w = if self.retire > 0.0 {
                at(&t.wl, i)
            } else {
                at(&t.wr, i)
            };
            let b = if self.retire > 0.0 {
                at(&t.bl, i)
            } else {
                at(&t.br, i)
            };
            self.ext = clamp(b - w - 1.5, 0.0, 6.0) + 1.05;
            want = self.retire * (w + self.ext - 1.05) - line;
        }
        // 코너에서 이미 쓰고 있는 접지력만큼 급제동과 급차선 변경을 줄여 스핀 방지
        let rel = v / max(8.0, at(&self.prof, i));
        let use_ = min(1.1, rel * rel) * smooth(1.0 / 800.0, 1.0 / 220.0, at(&t.lk, i).abs());
        let ease = if self.urge || self.halt != 0 && v < 24.0 {
            1.0
        } else if f1 {
            clamp(1.35 - use_ * 0.6, 0.65, 1.0)
        } else {
            clamp(1.35 - use_ * 0.95, 0.36, 1.0)
        };
        {
            let fs = if auto {
                1.0 + 0.4 * (c.spec.grip - 1.0)
            } else {
                1.0
            };
            let la = (if f1 { 22.0 } else { 8.5 })
                * fs
                * fs
                * (if self.urge { 1.35 } else { ease * ease });
            let rm = min(if f1 { 7.5 } else { 4.8 }, 0.4 + v * 0.3) * fs * ease;
            let dv = clamp((want - self.off) * 2.8, -rm, rm);
            self.off_v += clamp(dv - self.off_v, -la * dt, la * dt);
            self.off += self.off_v * dt;
        }
        let ahead = (i + 1) % n;
        let (a2, b3) = ((i + n - 2) % n, (i + 3) % n);
        if auto && v > 8.0 && self.rev <= 0.0 {
            c.hug(
                c.loc.d - (line + (at(&t.line, ahead) - line) * f + self.off),
                (at(&t.line, b3) - at(&t.line, a2)) / (5.0 * ds) * v + self.off_v,
                dt,
            );
        }
        let wob = (sin(self.t * 0.37 + self.seed * 7.0) + sin(self.t * 0.83 + self.seed * 3.0))
            * 0.12
            * (1.02 - self.skill)
            * 12.0;
        // --- 조향: 예견 추종 + 피드포워드 ---
        let look = 5.0
            + v * if auto {
                0.30 - 0.2 * smooth(40.0, 140.0, v)
            } else {
                0.30
            };
        let mut aim = self.off + wob;
        if self.weave != 0.0 {
            aim += self.weave;
        }
        let (tx, tz, _) = self.target(t, i, f, look, aim);
        let (dx, dz) = (tx - c.p[0], tz - c.p[2]);
        let (vx, vz) = (c.v[0], c.v[2]);
        let (fx, fz, rx, rz) = (-r_[2], -r_[8], r_[0], r_[6]);
        let lx = dx * rx + dz * rz;
        let d2 = dx * dx + dz * dz;
        let mut kap = 2.0 * lx / d2; // 우회전 +
        if auto && v > 10.0 {
            // 자율주행: 앞점을 보고 꺾으면 코너 안쪽으로 파고들므로 라인의 곡률을 그대로
            // 따르고 벗어난 만큼만 고친다
            let mut kx = 0.0;
            let mut g = -5i64;
            while (g as f64) < v * 0.3 / ds {
                kx = max(
                    kx,
                    at(&t.lk, (i as i64 + g).rem_euclid(n as i64) as usize).abs(),
                );
                g += 1;
            }
            let q = i as f64 + f + v * 0.055 / ds;
            let k0 = q.floor();
            let k = k0 as usize;
            let e = c.loc.d - (line + (at(&t.line, ahead) - line) * f + self.off);
            let u = (at(&t.line, b3) - at(&t.line, a2)) / (5.0 * ds) * v + self.off_v;
            // 아직 한 번도 노면을 찾지 않은 차는 진행 방향이 없다
            let w = if c.loc.ax == 0.0 && c.loc.az == 0.0 {
                u
            } else {
                vx * c.loc.az - vz * c.loc.ax
            };
            let ls = max(9.0, v * 0.24);
            let m = smooth(10.0, 18.0, v) * smooth(1.0 / 230.0, 1.0 / 110.0, kx);
            let kf = -(at(&t.lk, k % n) + (at(&t.lk, (k + 1) % n) - at(&t.lk, k % n)) * (q - k0))
                + clamp(e * 2.0 / (ls * ls) + (w - u) / v * 1.6 / ls, -0.05, 0.05);
            kap += (kf - kap) * m;
        }
        let ay = v * v * kap;
        let r = -c.w[1];
        let under = 0.0009;
        let mut del = atan(kap * (c.d.a + c.d.b))
            + if auto {
                clamp(ay * under, -0.05, 0.05)
            } else {
                ay * under
            };
        let beta = if v > 6.0 { atan2(c.v_r, v) } else { 0.0 };
        let rd = v * kap;
        del += (rd - r) * clamp(3.2 / max(v, 10.0), 0.03, 0.22) * (if f1 { 1.0 } else { 0.8 })
            + beta * 0.55 * if beta.abs() > 0.03 { 1.0 } else { 0.3 };
        let tf = if v > 5.0 {
            atan2(c.v_r - c.w[1] * c.d.a, v)
        } else {
            0.0
        };
        let am = 0.112 * 1.12;
        if v > 7.0 {
            del = clamp(del, tf - am, tf + am);
        }
        let mut st = clamp(
            del / (c.spec.lock * std::f64::consts::PI / 180.0),
            -1.0,
            1.0,
        );
        if auto {
            let m = 1.0 - 0.8 * smooth(50.0, 120.0, v);
            st = clamp(st, -m, m);
            if v > 15.0 {
                c.aim(rd + beta * 7.0, dt);
            }
        }
        c.steer += clamp(st - c.steer, -dt * 6.5, dt * 6.5);
        // --- 속도 ---
        let la = v * 0.045 + 1.0;
        let j = i + round(la / ds) as usize;
        let p0 = at(&self.prof, j % n);
        let p1 = at(
            &self.prof,
            (j + max(2.0, round(v * 0.06 / ds)) as usize) % n,
        );
        let mut vt = min(p0, p1 + 3.0);
        // 레이싱 라인에서 벗어나 달리면 실제로 도는 반지름이 작아지므로 그만큼 미리 감속
        let offp = max(self.off.abs(), want.abs() * 0.7);
        if offp > 0.8 {
            let w = smooth(0.8, 4.0, offp);
            let mut fac = 1.0;
            for q in [0.12, 0.4, 0.75, 1.15, 1.6] {
                let k = (i + round((v * q + 2.0) / ds) as usize) % n;
                let l = at(&t.lk, k).abs();
                let tk = at(&t.k, k).abs();
                if l < 1.0 / 900.0 && tk < 1.0 / 500.0 {
                    continue;
                }
                let e = l + w * max(0.0, tk * 1.04 - l);
                fac = min(
                    fac,
                    (max(l, 1.0 / 1200.0) / max(e, 1.0 / 1200.0)).sqrt() + q * 0.06,
                );
            }
            vt *= max(0.72, fac);
        }
        let dirty = if c.wake_l < 1.0 {
            1.0 - (1.0 - c.wake_l) * 0.42
        } else {
            1.0
        };
        let tk = c.compound().t;
        let mut hot = f64::NEG_INFINITY;
        let mut wear = f64::NEG_INFINITY;
        for w in &c.wh {
            let tm = &c.tyre_model;
            let d = (w.temp - tk)
                / if w.temp < tk {
                    tm.window_cold
                } else {
                    tm.window_hot
                };
            hot = max(hot, min(tm.temp_loss_cap, d * d));
            wear = max(wear, w.wear);
        }
        // 온도·마모 모델에서는 지금 접지력을 보고 줄인다
        let grip = c.tyre_grip();
        let sim = c.tyre_model.sim.is_some();
        let wear_k = if sim {
            grip.powf(0.55) * if f1 { 1.0 } else { self.tyre_model.base }
        } else if f1 {
            1.0 - self.tyre_model.f1_wear * wear
        } else {
            let a = &self.tyre_model;
            (1.0 - a.wear * wear) * (1.0 - a.temp * hot) * a.base
        };
        let calm = (if self.t < 45.0 { 0.955 } else { 1.0 })
            * (if self.close { 0.982 } else { 1.0 })
            * (1.0 - 0.05 * c.damage);
        vt = min(vt * calm * dirty * wear_k, lim);
        if sim && wear_k < 0.99 {
            // 제동 거리도 길어진다
            let decel = if f1 { 22.0 } else { 7.0 };
            vt = min(
                vt,
                crate::world::grip_limit(t, &self.prof, j % n, wear_k, decel),
            );
        }
        if c.road_grip < 1.0 {
            // 날씨: 코너 속도는 접지력의 제곱근 남짓, 제동은 접지력만큼
            let k = c.road_grip.powf(0.6);
            let decel = if f1 { 16.0 } else { 6.0 };
            vt = min(
                vt * k,
                crate::world::grip_limit(t, &self.prof, j % n, k, decel * k),
            );
        }
        self.v_t = vt;
        let ev = vt - v;
        let mut thr = clamp(ev * 0.55 + 0.55, 0.0, 1.0);
        let mut brk = 0.0;
        if p0 > v + 1.0 && at(&self.prof, (j + 30) % n) >= p0 - 0.5 && lim > 1e8 {
            thr = 1.0;
        }
        if ev < -0.55 {
            brk = min(
                clamp((-ev - 0.3) * 0.42, 0.0, 1.0),
                if v > 14.0 && !f1 && v - lim < 7.0 {
                    clamp(1.35 - use_, 0.35, 1.0)
                } else {
                    1.0
                },
            );
            thr = 0.0;
        }
        let sl = max(c.wh[2].sy.abs(), c.wh[3].sy.abs());
        if sl > 1.15 && v > 8.0 {
            thr *= clamp(1.0 - (sl - 1.15) * 2.2, 0.1, 1.0);
        }
        if c.steer.abs() > 0.5 {
            thr = min(thr, 0.75);
        }
        c.thr += clamp(thr - c.thr, -dt * 14.0, dt * 7.0);
        c.brk += clamp(brk - c.brk, -dt * 14.0, dt * 11.0);
        if c.brk > 0.02 && brk == 0.0 && ev > 0.3 {
            c.brk = 0.0;
        }
        c.aero_cmd = if self.zone[i] != 0.0
            && c.brk < 0.02
            && self.zone[(i + round(v * 0.5 / ds) as usize) % n] != 0.0
        {
            1.0
        } else {
            0.0
        };
        // 탈출: 막히면 뒤를 확인하고 후진한 뒤 방향을 틀어 재출발
        let (ttx, ttz) = (at(&t.tx, i), at(&t.tz, i));
        let al = fx * ttx + fz * ttz;
        let sd = or(sign(fx * ttz - fz * ttx), 1.0);
        let others = cars.into_iter().flatten();
        if self.rev > 0.0 {
            self.rev -= dt;
            let mut rear = false;
            for o in others {
                let p = o.p();
                let (ex, ez) = (p[0] - c.p[0], p[2] - c.p[2]);
                let b = -(ex * fx + ez * fz);
                let w = (ex * rx + ez * rz).abs();
                if b > 1.0
                    && b < c.d.hl + o.size().0 + 2.4 + max(0.0, or(o.v_f(), 0.0)) * 0.6
                    && w < 2.1
                {
                    rear = true;
                }
            }
            c.gear = -1;
            c.thr = if rear { 0.0 } else { 0.75 };
            c.brk = if rear { 0.8 } else { 0.0 };
            let turn = if al.abs() > 0.96 {
                or(-sign(want - (c.loc.d - line)), 1.0)
            } else {
                -sd
            };
            c.steer += clamp(turn * 0.85 - c.steer, -dt * 5.0, dt * 5.0);
            if self.rev <= 0.0 {
                c.gear = 1;
                self.stuck = 0.4;
                self.jam = 1.5;
            }
        } else if c.v_f.abs() < 2.0 && !c.hold && !truthy(self.retire) {
            let b = if c.loc.d > 0.0 {
                at(&t.bl, i)
            } else {
                at(&t.br, i)
            };
            let mut front = al < 0.75 || c.loc.d.abs() > b - 2.6;
            let mut moving = false;
            for o in others {
                let p = o.p();
                let (ex, ez) = (p[0] - c.p[0], p[2] - c.p[2]);
                let a = ex * fx + ez * fz;
                let w = (ex * rx + ez * rz).abs();
                if a > 0.0 && a < c.d.hl + o.size().0 + 2.6 && w < 2.0 {
                    if o.v_f().abs() > 1.2 {
                        moving = true;
                    } else {
                        front = true;
                    }
                }
            }
            self.stuck += if moving {
                0.0
            } else if front {
                dt
            } else {
                dt * 0.4
            };
            if self.stuck > 1.6 && front && self.tried < 3 {
                self.rev = 1.3 + 0.4 * f64::from(self.tried);
                self.tried += 1;
                self.stuck = 0.0;
            }
        } else if v > 8.0 {
            self.stuck = 0.0;
            self.tried = 0;
        }
    }
}
