//! 차량 동역학 (`physics.js`): 6자유도 차체, 서스펜션 4개, 복합 슬립 타이어,
//! 하이브리드 파워유닛, 액티브 에어로, 충돌과 파손.
//!
//! - 시간 간격은 [`STEP`] (1/1000 s). [`Car::control`]은 1/125 s마다 한 번,
//!   [`Car::step`]은 [`STEP`]마다 부른다.
//! - 전역 상태는 없다. 접지력 단계는 [`PhysicsContext`]로 넘기고, 원본이
//!   `Math.random`을 쓰던 곳은 `rnd` 인자를 받는다.
//! - 계산 순서는 원본과 같게 유지한다. 식을 정리하면 결과가 갈라진다.

use std::sync::OnceLock;

use crate::vehicles::{
    fsd_spec, Compound, Push, Spec, SpecPatch, TyreId, TyreModel, VehicleDef, FSD, SPEC,
};
pub use crate::vehicles::{Grip, VehicleId};

mod flight;
pub(crate) mod m;
mod road;
mod step;

pub use flight::FlightInput;
pub use road::{Loc, Pit, TrackQuery};

pub const G: f64 = 9.81;
pub const RHO: f64 = 1.2;
pub const STEP: f64 = 1.0 / 1000.0;
pub const MUX: f64 = 2.04;
pub const MUY: f64 = 2.03;

const KP: f64 = 0.105;
const LS: f64 = 0.072;
const FZ0: f64 = 3200.0;
const LX: [f64; 2] = [-0.55, 0.55];

/// `AP = tan(6.6°)`: 타이어 최대 슬립각의 탄젠트.
#[inline]
fn tan_peak() -> f64 {
    static AP: OnceLock<f64> = OnceLock::new();
    *AP.get_or_init(|| m::tan(6.6 * std::f64::consts::PI / 180.0))
}

/// 노면별 접지력: 도로, 연석, 잔디, 자갈, 포장 대피로, 흙, 진흙, 모래.
pub const SURF_MU: [f64; 8] = [1.0, 0.96, 0.5, 0.56, 0.95, 0.76, 0.52, 0.56];
/// 노면별 구름 저항.
pub const SURF_DRAG: [f64; 8] = [0.0, 0.004, 0.06, 0.34, 0.006, 0.012, 0.10, 0.085];
/// 오프로드 타이어의 접지력.
pub const SURF_MU_OFF: [f64; 8] = [0.92, 0.92, 0.92, 0.86, 0.93, 1.0, 0.86, 0.86];
/// 오프로드 타이어의 구름 저항.
pub const SURF_DRAG_OFF: [f64; 8] = [0.0, 0.004, 0.02, 0.10, 0.006, 0.008, 0.035, 0.03];

/// 원본의 `DIM`.
pub const DIM_WB: f64 = 3.4;
pub const DIM_A: f64 = 1.85;

/// 원본에서 실행 중에 바뀌던 전역 값.
#[derive(Debug, Clone, Default)]
pub struct PhysicsContext {
    /// 접지력 단계 (`GP`).
    pub grip: Grip,
    /// 플레이어가 바꾼 차량 이름 (`VEH[k].name`), [`VehicleId`] 순서.
    pub names: [Option<String>; 21],
}

impl PhysicsContext {
    /// `setGrip(k)`
    pub fn set_grip(&mut self, key: &str) {
        self.grip = Grip::from_key(key);
    }

    pub fn name(&self, id: VehicleId) -> &str {
        self.names[id as usize].as_deref().unwrap_or(id.def().name)
    }
}

/// 드리프트 회전력: 접지력 높은 차일수록 작게 돈다 (`DK[type] || 1`).
fn drift_k(id: VehicleId) -> f64 {
    match id {
        VehicleId::F1 => 1.7,
        VehicleId::Hyper => 1.45,
        VehicleId::Hk731 => 2.4,
        VehicleId::Sky => 2.0,
        VehicleId::Stella => 1.12,
        VehicleId::Nero => 1.12,
        _ => 1.0,
    }
}

pub fn lat_k(s: &Spec, gp: &Grip) -> f64 {
    if m::truthy(s.cheat) {
        1.0
    } else {
        m::min(gp.lat, m::or(s.gmax.unwrap_or(f64::NAN), 9.0))
    }
}

pub fn brk_k(s: &Spec, gp: &Grip) -> f64 {
    if m::truthy(s.cheat) {
        1.0
    } else {
        m::min(gp.brk, m::or(s.gmax.unwrap_or(f64::NAN), 9.0) * 1.05)
    }
}

/// `roadMu(T, S)`: 트랙 샘플별 마찰 계수. 흙길(`rs`)이 없는 트랙은 부르지 않는다.
pub fn road_mu(rs: &[u8], off: Option<f64>) -> Vec<f32> {
    let off = m::or(off.unwrap_or(f64::NAN), 0.0);
    rs.iter()
        .map(|&s| {
            let s = usize::from(s);
            (SURF_MU[s] + (SURF_MU_OFF[s] - SURF_MU[s]) * off) as f32
        })
        .collect()
}

/// 정규화 전 매직 포뮬러.
pub fn mf(s: f64) -> f64 {
    let bs = 1.62 * s;
    m::sin(1.52 * m::atan(bs - 0.1 * (bs - m::atan(bs)))) * 1.0
}

/// `MFN`: s=1 부근의 최댓값이 1이 되게 하는 배율.
pub fn mfn() -> f64 {
    static MFN: OnceLock<f64> = OnceLock::new();
    *MFN.get_or_init(|| {
        let mut best = 0.0;
        let mut s = 0.0;
        while s < 3.0 {
            best = m::max(best, mf(s));
            s += 0.01;
        }
        1.0 / best
    })
}

pub fn mu_load(fz: f64) -> f64 {
    m::max(0.62, 1.0 - LS * (fz - FZ0) / FZ0)
}

pub fn pow_curve(rpm: f64, shape: crate::vehicles::Shape) -> f64 {
    use crate::vehicles::Shape;
    match shape {
        Shape::Ev => m::min(1.0, (rpm + 1500.0) / 4200.0),
        Shape::Turbo => {
            let x = m::min(1.0, rpm / 10200.0);
            if rpm < 12700.0 {
                1.0 - m::pow(1.0 - x, 2.1) * 0.92
            } else {
                m::max(0.0, 1.0 - (rpm - 12700.0) / 500.0)
            }
        }
        _ => ice_curve(rpm),
    }
}

/// 연료 유량 제한: 10,500rpm부터 최고 출력 유지.
pub fn ice_curve(rpm: f64) -> f64 {
    if rpm < 4000.0 {
        return 0.3 * rpm / 4000.0;
    }
    if rpm < 10500.0 {
        let x = (rpm - 4000.0) / 6500.0;
        return 0.3 + 0.7 * (1.0 - m::pow(1.0 - x, 1.55));
    }
    if rpm < 12600.0 {
        1.0
    } else {
        m::max(0.0, 1.0 - (rpm - 12600.0) / 500.0)
    }
}

pub fn mgu_limit(kmh: f64, boost: bool) -> f64 {
    if boost {
        m::clamp(7100.0 - 20.0 * kmh, 0.0, 350.0) / 350.0
    } else {
        let v = if kmh < 340.0 {
            1800.0 - 5.0 * kmh
        } else {
            6900.0 - 20.0 * kmh
        };
        m::clamp(v, 0.0, 350.0) / 350.0
    }
}

/// 바퀴 하나. 순서는 앞왼쪽, 앞오른쪽, 뒤왼쪽, 뒤오른쪽.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Wheel {
    pub i: usize,
    pub front: bool,
    pub lx: f64,
    pub lz: f64,
    /// 회전 속도 (rad/s).
    pub om: f64,
    pub kap: f64,
    /// 서스펜션 압축.
    pub x: f64,
    pub xv: f64,
    pub fz: f64,
    pub fx: f64,
    pub fy: f64,
    pub sx: f64,
    pub sy: f64,
    pub slip: f64,
    /// 타이어 표면 온도 (원본 `T`).
    pub temp: f64,
    pub core: f64,
    pub wear: f64,
    pub rot: f64,
    pub surf: u8,
    pub o: Loc,
    pub vx: f64,
    pub vy: f64,
    pub cx: f64,
    pub cy: f64,
    pub cz: f64,
    pub mu: f64,
    /// 날씨 ([`crate::weather`]).
    pub slick: Slick,
}

/// 날씨가 바퀴 하나의 접지에 주는 영향. 기본값(0)은 원본과 같다.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Slick {
    /// 잃는 접지력 비율.
    pub loss: f64,
    /// 0..1: 한계 뒤에도 천천히 미끄러지는 정도.
    pub soft: f64,
    /// 푹신한 눈의 구름 저항.
    pub drag: f64,
}

/// 부위별 손상 0..1 (`dm`): 앞, 뒤, 왼쪽, 오른쪽(`k`), 엔진.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Damage {
    pub f: f64,
    pub r: f64,
    pub l: f64,
    pub k: f64,
    pub e: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DentKind {
    Scrape,
    Front,
    Rear,
    CornerF,
    CornerR,
    Side,
}

impl DentKind {
    pub fn key(self) -> &'static str {
        match self {
            DentKind::Scrape => "scrape",
            DentKind::Front => "front",
            DentKind::Rear => "rear",
            DentKind::CornerF => "cornerF",
            DentKind::CornerR => "cornerR",
            DentKind::Side => "side",
        }
    }
}

/// 외형 변형 기록 (`dents`의 항목). 최대 24개.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dent {
    pub kind: DentKind,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub dx: f64,
    pub dz: f64,
    pub s: f64,
    pub vt: f64,
    pub wall: Option<f64>,
    /// 모양 난수.
    pub sd: Option<f64>,
}

/// 운전자 종류 (`car.driver`). AI 상태는 AI 모듈이 가진다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DriverKind {
    #[default]
    None,
    Ai,
    Human,
}

/// 줄의 연결 (`car.rope`, `car.hookR`). 객체 참조 대신 번호를 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RopeLink {
    /// 로프 번호.
    pub rope: usize,
    /// 반대쪽 차의 `id`.
    pub other: usize,
}

/// 차 한 대의 상태. 필드 이름은 원본 `Car`를 따른다.
#[derive(Debug, Clone)]
pub struct Car {
    /// 월드가 정하는 번호.
    pub id: usize,
    pub kind: VehicleId,
    pub d: &'static VehicleDef,
    pub gears: [f64; 9],
    pub push: Option<Push>,
    /// 자율주행 단계. 0은 순정.
    pub fsd: usize,
    /// 생성할 때 받은 조절값.
    pub given: SpecPatch,
    pub spec: Spec,
    pub tyre: TyreId,
    /// 타이어 온도, 마모 상수. 기본값은 원본과 같다.
    pub tyre_model: TyreModel,

    // 제원에서 계산한 값
    pub m: f64,
    pub ix: f64,
    pub iy: f64,
    pub iz: f64,
    pub kf: f64,
    pub kr: f64,
    pub cf: f64,
    pub cr: f64,
    pub arf: f64,
    pub arr: f64,
    pub sag_f: f64,
    pub sag_r: f64,
    /// 정지 상태 지상고.
    pub hr: f64,
    pub brake_max: f64,

    // 강체
    pub p: [f64; 3],
    pub v: [f64; 3],
    pub q: [f64; 4],
    /// 차체 좌표 각속도.
    pub w: [f64; 3],
    /// 행 우선 3x3. 앞 = `(-R[2], -R[5], -R[8])`.
    pub r: [f64; 9],
    pub wh: [Wheel; 4],
    pub loc: Loc,

    // 조작
    /// -1..1, 우회전 +.
    pub steer: f64,
    pub thr: f64,
    pub brk: f64,
    /// -1 후진, 1..8.
    pub gear: i32,
    pub rpm: f64,
    pub shift_t: f64,
    pub shift_up: Option<bool>,
    /// 방금 바꾼 방향. 읽은 쪽이 0으로 지운다.
    pub shifted: i32,
    pub hold: bool,

    // 에너지, 공력
    pub soc: f64,
    pub aero: f64,
    pub aero_cmd: f64,
    pub boost: bool,
    pub deploy_mode: u8,
    pub p_mgu: f64,
    pub lap_harv: f64,
    /// 드리프트 부스터 남은 시간.
    pub nitro: f64,
    pub nitro_l: usize,
    /// 부스터 최고속 (km/h). 0이면 345.
    pub vtop: f64,

    // 보조
    pub tc_on: bool,
    pub abs_on: bool,
    pub auto: bool,
    pub esc_on: bool,
    pub tc: f64,
    pub abs: [f64; 2],
    pub god: bool,
    pub tame: bool,

    // 계측
    pub speed: f64,
    pub v_f: f64,
    pub v_r: f64,
    pub df: f64,
    pub g_lat: f64,
    pub g_lon: f64,
    pub g_vert: f64,
    /// 도로 위 바퀴 수. 첫 `step` 전에는 없다.
    pub on_track: Option<u32>,
    pub air_t: f64,
    pub jumped: f64,
    pub wake_d: f64,
    pub wake_l: f64,
    /// 슬립스트림 세기 (월드가 표시용으로 쓴다).
    pub tow: f64,

    // 파손
    pub scrape: f64,
    pub hit: f64,
    pub damage: f64,
    pub dm: Damage,
    pub dents: Vec<Dent>,
    /// 부딪혀도 서로 조금만 찌그러진다 (경찰차).
    pub soft: bool,
    pub lost: [bool; 4],
    pub dead: bool,
    pub dent_n: u32,
    pub sc_t: u32,
    pub lost_ev: u32,
    pub fixed: u32,
    pub smashed: bool,

    // 드리프트
    pub dz: f64,
    pub d_b: f64,

    // 비행: air 1 = 비행, 2 = 트랙 위로 자동 착륙
    pub air: u8,
    pub fly: f64,
    pub f_y: f64,
    pub f_p: f64,
    pub f_b: f64,
    pub f_h: f64,
    pub f_g: f64,
    pub f_v: f64,
    pub f_i: FlightInput,
    pub fly_gh: Option<f64>,
    /// 착륙 유도에 쓰는 속도 프로파일.
    pub f_prof: Option<std::sync::Arc<[f32]>>,
    pub fly_cd: f64,
    pub landed: bool,
    pub land_s: Option<f64>,

    // 월드, 로프, 견인, 보행자가 함께 보는 값
    pub driver: DriverKind,
    pub far: bool,
    pub ghost: bool,
    pub asleep: bool,
    pub parked: bool,
    /// AI가 피트에 드나드는 중: 다른 차와 부딪히지 않는다.
    pub pit_lane: bool,
    /// 바람 (m/s, x와 z).
    pub wind: [f64; 2],
    /// 날씨로 남은 앞길의 접지력. 맑으면 1.
    pub road_grip: f64,
    pub kin: bool,
    pub towed: bool,
    pub wait_tow: bool,
    pub lit: bool,
    pub bed_a: f64,
    pub bed_z: f64,
    pub rope: Option<RopeLink>,
    pub hook_r: Option<RopeLink>,
}

impl Car {
    /// `new Car(track, spec, tyre, type)`
    pub fn new(given: SpecPatch, tyre: TyreId, kind: VehicleId) -> Car {
        let d = kind.def();
        let mut car = Car {
            id: 0,
            kind,
            d,
            gears: d.gears,
            push: d.push,
            fsd: 0,
            given,
            spec: SPEC,
            tyre,
            tyre_model: TyreModel::original(),
            m: 0.0,
            ix: 0.0,
            iy: 0.0,
            iz: 0.0,
            kf: 0.0,
            kr: 0.0,
            cf: 0.0,
            cr: 0.0,
            arf: 0.0,
            arr: 0.0,
            sag_f: 0.0,
            sag_r: 0.0,
            hr: 0.0,
            brake_max: 0.0,
            p: [0.0; 3],
            v: [0.0; 3],
            q: [0.0, 0.0, 0.0, 1.0],
            w: [0.0; 3],
            r: [0.0; 9],
            wh: [Wheel::default(); 4],
            loc: Loc::default(),
            steer: 0.0,
            thr: 0.0,
            brk: 0.0,
            gear: 1,
            rpm: 4500.0,
            shift_t: 0.0,
            shift_up: None,
            shifted: 0,
            hold: false,
            soc: 0.0,
            aero: 0.0,
            aero_cmd: 0.0,
            boost: false,
            deploy_mode: 1,
            p_mgu: 0.0,
            lap_harv: 0.0,
            nitro: 0.0,
            nitro_l: 0,
            vtop: 0.0,
            tc_on: true,
            abs_on: true,
            auto: true,
            esc_on: true,
            tc: 1.0,
            abs: [1.0, 1.0],
            god: false,
            tame: false,
            speed: 0.0,
            v_f: 0.0,
            v_r: 0.0,
            df: 0.0,
            g_lat: 0.0,
            g_lon: 0.0,
            g_vert: 1.0,
            on_track: None,
            air_t: 0.0,
            jumped: 0.0,
            wake_d: 1.0,
            wake_l: 1.0,
            tow: 0.0,
            scrape: 0.0,
            hit: 0.0,
            damage: 0.0,
            dm: Damage::default(),
            soft: false,
            dents: Vec::with_capacity(25),
            lost: [false; 4],
            dead: false,
            dent_n: 0,
            sc_t: 0,
            lost_ev: 0,
            fixed: 0,
            smashed: false,
            dz: 0.0,
            d_b: 0.0,
            air: 0,
            fly: 0.0,
            f_y: 0.0,
            f_p: 0.0,
            f_b: 0.0,
            f_h: 0.0,
            f_g: 0.0,
            f_v: 0.0,
            f_i: FlightInput::default(),
            fly_gh: None,
            f_prof: None,
            fly_cd: 0.0,
            landed: false,
            land_s: None,
            driver: DriverKind::None,
            far: false,
            ghost: false,
            asleep: false,
            parked: false,
            pit_lane: false,
            wind: [0.0; 2],
            road_grip: 1.0,
            kin: false,
            towed: false,
            wait_tow: false,
            lit: false,
            bed_a: 0.0,
            bed_z: 0.0,
            rope: None,
            hook_r: None,
        };
        car.set_spec(&given);
        for (i, w) in car.wh.iter_mut().enumerate() {
            let front = i < 2;
            let side = if i % 2 == 1 { 1.0 } else { -1.0 };
            *w = Wheel {
                i,
                front,
                lx: side * if front { d.tf } else { d.tr } / 2.0,
                lz: if front { -d.a } else { d.b },
                temp: car.tyre_model.start_temp,
                core: car.tyre_model.start_temp,
                ..Wheel::default()
            };
        }
        car.soc = car.spec.battery;
        car
    }

    /// 지금 끼운 타이어.
    pub fn compound(&self) -> &'static Compound {
        self.tyre.compound()
    }

    /// `spec.hcg || d.HCG`
    pub fn hcg(&self) -> f64 {
        m::or(self.spec.hcg.unwrap_or(f64::NAN), self.d.hcg)
    }

    pub fn set_spec(&mut self, s: &SpecPatch) {
        let d = self.d;
        let (a, b, rw, kf, kr) = (d.a, d.b, d.rw, d.kf, d.kr);
        let wb = a + b;
        let mut spec = SPEC;
        spec.apply(&d.spec);
        spec.apply(s);
        self.spec = spec;
        let mass = spec.mass;
        self.m = mass;
        self.ix = mass
            * if self.kind == VehicleId::F1 {
                0.16
            } else {
                0.3
            }; // roll
        self.iy = mass * 1.32; // yaw
        self.iz = mass * 1.22; // pitch
        self.kf = kf * spec.spring_f;
        self.kr = kr * spec.spring_r;
        let wf = mass * G * b / wb / 2.0;
        let wr = mass * G * a / wb / 2.0;
        self.cf = 2.0 * 0.75 * m::sqrt(self.kf * mass * 0.23);
        self.cr = 2.0 * 0.75 * m::sqrt(self.kr * mass * 0.27);
        self.arf = d.arf * spec.arb_f;
        self.arr = d.arr * spec.arb_r;
        self.sag_f = wf / self.kf;
        self.sag_r = wr / self.kr;
        self.hr = d.hr * spec.ride;
        self.brake_max = 30500.0
            * spec.brake
            * m::max(1.0, spec.grip)
            * rw
            * (if m::truthy(spec.cheat) { 2.0 } else { 1.0 });
    }

    /// `car.stock`: `{ ...SPEC, ...d.spec, ...given }`
    pub fn stock(&self) -> Spec {
        let mut s = SPEC;
        s.apply(&self.d.spec);
        s.apply(&self.given);
        s
    }

    /// 자율주행 단계에 맞춰 성능을 바꾼다 (0: 순정). `dirt`는 `track.dirt`.
    pub fn set_fsd(&mut self, level: usize, dirt: f64) {
        if !self.d.auto || self.fsd == level {
            return;
        }
        let h0 = self.hcg();
        let b = self.stock();
        let f = FSD.get(level).and_then(|f| f.boost);
        let spec = self.given.merged(&fsd_spec(level, &b, self.d, dirt));
        self.set_spec(&spec);
        self.fsd = level;
        self.push = match f {
            Some(f) => Some(Push {
                v0: 0.0,
                a: f.a,
                b: f.b,
                vt: f.v / 3.6,
                fix: true,
            }),
            None => self.d.push,
        };
        if level == 1 && (self.damage > 0.0 || !self.dents.is_empty() || self.lost.contains(&true))
        {
            self.repair();
        }
        let k = self.hcg() - h0;
        self.p[0] += self.r[1] * k;
        self.p[1] += self.r[4] * k;
        self.p[2] += self.r[7] * k;
    }

    /// `place(fi, d, kmh)`: 트랙 위에 놓는다.
    pub fn place<T: TrackQuery + ?Sized>(&mut self, track: &T, fi: f64, d: f64, kmh: f64) {
        let place_temp = self.tyre_model.place_temp;
        let rw = self.d.rw;
        let hcg = self.hcg();
        let o = track.at(fi, d);
        let (fx, fz, fy) = (o.ax, o.az, o.sl);
        let l = m::hypot3(fx, fy, fz);
        let f = [fx / l, fy / l, fz / l];
        let u = [o.nx, o.ny, o.nz];
        let r = cross(f, u);
        self.from_axes(r, u, [-f[0], -f[1], -f[2]]);
        self.p = [o.x + u[0] * hcg, o.y + u[1] * hcg, o.z + u[2] * hcg];
        let v = kmh / 3.6;
        self.v = [f[0] * v, f[1] * v, f[2] * v];
        self.w = [0.0; 3];
        self.air = 0;
        self.fly = 0.0;
        self.loc.i = o.i;
        self.loc.f = o.f;
        self.loc.d = d;
        let (sag_f, sag_r) = (self.sag_f, self.sag_r);
        for w in &mut self.wh {
            w.om = v / rw;
            w.o.i = o.i;
            w.sx = 0.0;
            w.sy = 0.0;
            w.x = if w.front { sag_f } else { sag_r };
            let t = m::max(w.temp, place_temp);
            w.core = t;
            w.temp = t;
        }
        self.gear = 1;
        while self.gear < 8
            && kmh > self.gears[self.gear as usize] * self.spec.final_drive * self.d.up / 1070.0
        {
            self.gear += 1;
        }
        self.rotm();
        self.speed = v;
        self.v_f = v;
        self.v_r = 0.0;
        self.steer = 0.0;
        self.hit = 0.0;
    }

    /// 축 벡터(오른쪽, 위, 뒤)로 자세를 정한다.
    pub fn from_axes(&mut self, x: [f64; 3], y: [f64; 3], z: [f64; 3]) {
        let (m00, m10, m20) = (x[0], x[1], x[2]);
        let (m01, m11, m21) = (y[0], y[1], y[2]);
        let (m02, m12, m22) = (z[0], z[1], z[2]);
        let t = m00 + m11 + m22;
        self.q = if t > 0.0 {
            let s = 0.5 / m::sqrt(t + 1.0);
            [(m21 - m12) * s, (m02 - m20) * s, (m10 - m01) * s, 0.25 / s]
        } else if m00 > m11 && m00 > m22 {
            let s = 2.0 * m::sqrt(1.0 + m00 - m11 - m22);
            [0.25 * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s]
        } else if m11 > m22 {
            let s = 2.0 * m::sqrt(1.0 + m11 - m00 - m22);
            [(m01 + m10) / s, 0.25 * s, (m12 + m21) / s, (m02 - m20) / s]
        } else {
            let s = 2.0 * m::sqrt(1.0 + m22 - m00 - m11);
            [(m02 + m20) / s, (m12 + m21) / s, 0.25 * s, (m10 - m01) / s]
        };
    }

    /// 쿼터니언에서 회전 행렬을 만든다.
    pub fn rotm(&mut self) {
        let [x, y, z, w] = self.q;
        let r = &mut self.r;
        r[0] = 1.0 - 2.0 * (y * y + z * z);
        r[1] = 2.0 * (x * y - z * w);
        r[2] = 2.0 * (x * z + y * w);
        r[3] = 2.0 * (x * y + z * w);
        r[4] = 1.0 - 2.0 * (x * x + z * z);
        r[5] = 2.0 * (y * z - x * w);
        r[6] = 2.0 * (x * z - y * w);
        r[7] = 2.0 * (y * z + x * w);
        r[8] = 1.0 - 2.0 * (x * x + y * y);
    }

    /// 프레임(1/125 s) 단위 처리: 변속, 방호벽.
    pub fn control<T: TrackQuery + ?Sized>(&mut self, track: &T, rnd: &mut dyn FnMut() -> f64) {
        if self.air != 0 {
            self.hit *= 0.9;
            return;
        }
        let g = self.gear;
        let gr = self.gears;
        let up = self.d.up;
        let kpr = gr[g.max(1) as usize] * self.spec.final_drive;
        let rpm = m::abs((self.wh[2].om + self.wh[3].om) * 0.5) * self.d.rw * 3.6 / kpr * 1000.0;
        if self.shift_t <= 0.0 {
            let g_u = g.max(0) as usize;
            if self.auto {
                if g > 0 && g < 8 && gr[g_u + 1] > gr[g_u] && rpm > up && self.thr > 0.1 {
                    self.shift(1);
                } else if g > 1 {
                    let k = if self.brk > 0.05 {
                        0.962
                    } else if self.thr > 0.9 {
                        0.928
                    } else {
                        0.834
                    };
                    if rpm * gr[g_u] / gr[g_u - 1] < up * k && self.v_f > 1.0 {
                        self.shift(-1);
                    }
                }
            } else if g > 1 && rpm < up * 0.36 {
                self.shift(-1);
            }
        }
        self.walls(track, rnd);
    }

    /// 기어를 `d`만큼 바꾼다. 못 바꾸면 `false`.
    pub fn shift(&mut self, d: i32) -> bool {
        let n = self.gear + d;
        if !(1..=8).contains(&n) || self.shift_t > 0.0 {
            return false;
        }
        if d < 0 {
            let r =
                m::abs(self.v_f) * 3.6 / (self.gears[n as usize] * self.spec.final_drive) * 1000.0;
            if r > self.d.red * 1.03 {
                return false;
            }
        }
        self.gear = n;
        self.shift_up = Some(d > 0);
        self.shift_t = if d > 0 { 0.022 } else { 0.035 };
        self.shifted = d;
        true
    }

    /// 피트월과 방호벽.
    pub fn walls<T: TrackQuery + ?Sized>(&mut self, track: &T, rnd: &mut dyn FnMut() -> f64) {
        let d = self.d;
        let mut o = Loc::default();
        self.hit *= 0.9;
        if let Some(c) = track.open_city() {
            c.push_car(self, rnd);
            return;
        }
        let pit = track.pit();
        let len = track.len();
        let wrap = |s: f64| if s > len / 2.0 { s - len } else { s };
        let s0 = wrap(track.s(self.loc.i));
        // 피트월
        if s0 > pit.a - 5.0 && s0 < pit.b + 5.0 && self.loc.d * pit.side > 0.0 {
            let w = |i| {
                if pit.side > 0.0 {
                    track.wl(i)
                } else {
                    track.wr(i)
                }
            };
            let ce = self.loc.d * pit.side - w(self.loc.i) - pit.off0;
            let out = if ce > 0.0 { 1.0 } else { -1.0 };
            if m::abs(ce) < 3.4 {
                for &[lx, lz] in &d.hull {
                    let wx = self.p[0] + self.r[0] * lx + self.r[2] * lz;
                    let wz = self.p[2] + self.r[6] * lx + self.r[8] * lz;
                    o.i = self.loc.i;
                    track.locate(wx, wz, self.p[1], o.i, &mut o);
                    let s1 = wrap(track.s(o.i));
                    if s1 < pit.a || s1 > pit.b {
                        continue;
                    }
                    let pen = 0.3 - out * (o.d * pit.side - w(o.i) - pit.off0);
                    if pen <= 0.0 || pen > 1.6 {
                        continue;
                    }
                    let sg = pit.side * out;
                    let nx = sg * o.az;
                    let nz = -sg * o.ax;
                    self.p[0] += nx * pen;
                    self.p[2] += nz * pen;
                    let (rx, rz) = (wx - self.p[0], wz - self.p[2]);
                    self.impulse(rx, rz, nx, nz, 0.15, 0.28, rnd);
                }
            }
        }
        if m::min(
            track.bl(self.loc.i) - self.loc.d,
            track.br(self.loc.i) + self.loc.d,
        ) > 4.2
        {
            return;
        }
        for &[lx, lz] in &d.hull {
            let wx = self.p[0] + self.r[0] * lx + self.r[2] * lz;
            let wz = self.p[2] + self.r[6] * lx + self.r[8] * lz;
            o.i = self.loc.i;
            track.locate(wx, wz, self.p[1], o.i, &mut o);
            let left = o.d > 0.0;
            let b = |i| if left { track.bl(i) } else { track.br(i) };
            let lim = track.lerp_barrier(left, o.i, o.f);
            let pen = m::abs(o.d) - lim;
            if pen <= 0.0 {
                continue;
            }
            let sl = (b((o.i + 1) % track.n()) - b(o.i)) / track.ds();
            let sg = if left { -1.0 } else { 1.0 };
            let mut nx = sg * o.az - sl * o.ax * 1.0;
            let mut nz = -sg * o.ax - sl * o.az;
            let l = m::hypot2(nx, nz);
            nx /= l;
            nz /= l;
            self.p[0] += nx * pen;
            self.p[2] += nz * pen;
            let (rx, rz) = (wx - self.p[0], wz - self.p[2]);
            self.impulse(rx, rz, nx, nz, 0.18, 0.28, rnd);
        }
    }

    fn push_dent(&mut self, dent: Dent) {
        self.dent_n += 1;
        self.dents.push(dent);
        if self.dents.len() > 24 {
            self.dents.remove(0);
        }
    }

    /// 파손: 충격 위치(월드 상대), 방향, 세기 → 부위별 손상과 외형 변형 기록.
    #[allow(clippy::too_many_arguments)]
    pub fn dent(
        &mut self,
        rx: f64,
        rz: f64,
        nx: f64,
        nz: f64,
        s: f64,
        vt: f64,
        wall: f64,
        rnd: &mut dyn FnMut() -> f64,
    ) {
        if self.god || self.fsd == 1 {
            return;
        }
        let ar = m::or(self.d.armor.unwrap_or(f64::NAN), 1.0);
        let cheat = m::truthy(self.spec.cheat);
        let r = self.r;
        if s < 1.5 && m::abs(vt) > 14.0 && m::truthy(self.v_f) {
            self.sc_t += 1;
            if self.sc_t % 9 == 0 && !cheat {
                let sd = m::or(m::sign(r[0] * rx + r[6] * rz), 1.0);
                let z = (rnd() - 0.5) * 1.5;
                let dent = Dent {
                    kind: DentKind::Scrape,
                    x: sd * self.d.hw,
                    y: 0.3,
                    z,
                    dx: -sd,
                    dz: 0.0,
                    s: 3.0 + s,
                    vt,
                    wall: None,
                    sd: None,
                };
                let side = if sd < 0.0 {
                    &mut self.dm.l
                } else {
                    &mut self.dm.k
                };
                *side = m::min(1.0, *side + 0.002);
                self.push_dent(dent);
                return;
            }
        }
        if s < 2.2 || cheat {
            return;
        }
        let lx = r[0] * rx + r[6] * rz;
        let lz = r[2] * rx + r[8] * rz;
        let dx = r[0] * nx + r[6] * nz;
        let dz = r[2] * nx + r[8] * nz;
        let k = m::max(0.0, s - 3.2)
            * if self.kind == VehicleId::F1 {
                0.018
            } else {
                0.013
            }
            * ar;
        let d = self.d;
        let ad = |v: &mut f64, add: f64| *v = m::min(1.0, *v + add);
        if lz < -d.a * 0.55 {
            ad(&mut self.dm.f, k * (0.35 + 0.65 * m::abs(dz)));
        }
        if lz > d.b * 0.55 {
            ad(&mut self.dm.r, k * (0.35 + 0.65 * m::abs(dz)));
        }
        if m::abs(dx) > 0.35 {
            let side = if lx < 0.0 {
                &mut self.dm.l
            } else {
                &mut self.dm.k
            };
            ad(side, k * m::abs(dx));
        }
        if s > 11.0 {
            let engine_side = lz * m::or(d.eng.unwrap_or(f64::NAN), 1.0) > 0.0;
            ad(
                &mut self.dm.e,
                (s - 11.0) * 0.008 * ar * if engine_side { 1.5 } else { 0.6 },
            );
        }
        let dm = self.dm;
        self.damage = m::max_of([dm.f, dm.r, dm.l, dm.k, dm.e]);
        let t2 = m::abs(vt);
        let kind = if t2 > s * 2.2 && m::abs(dx) > 0.7 {
            DentKind::Scrape
        } else if m::abs(dz) > 0.72 {
            if m::abs(lx) < 0.5 {
                if lz < 0.0 {
                    DentKind::Front
                } else {
                    DentKind::Rear
                }
            } else if lz < 0.0 {
                DentKind::CornerF
            } else {
                DentKind::CornerR
            }
        } else if m::abs(dx) > 0.72 && m::abs(lz) < d.a * 0.8 {
            DentKind::Side
        } else if lz < 0.0 {
            DentKind::CornerF
        } else {
            DentKind::CornerR
        };
        let y = 0.1 + rnd() * 0.25;
        let sd = rnd() * 99.0;
        self.push_dent(Dent {
            kind,
            x: lx,
            y,
            z: lz,
            dx,
            dz,
            s: 2.0 + (s - 2.0) * 0.7,
            vt,
            wall: Some(wall),
            sd: Some(sd),
        });
        if s > if self.kind == VehicleId::F1 {
            15.0
        } else {
            21.0
        } {
            for i in 0..4 {
                let w = &self.wh[i];
                let dmg = if w.lx < 0.0 { self.dm.l } else { self.dm.k }
                    + if w.front { self.dm.f } else { self.dm.r };
                if !self.lost[i] && m::hypot2(w.lx - lx, w.lz - lz) < 1.45 && dmg > 1.05 {
                    self.lost[i] = true;
                    self.wh[i].wear = 1.0;
                    self.lost_ev += 1;
                    break;
                }
            }
        }
    }

    pub fn set_tyre(&mut self, t: TyreId) {
        let start_temp = match &self.tyre_model.sim {
            Some(s) => s.pit_temp(t),
            None => self.tyre_model.start_temp,
        };
        self.tyre = t;
        for w in &mut self.wh {
            w.wear = 0.0;
            w.core = start_temp;
            w.temp = start_temp;
        }
    }

    pub fn repair(&mut self) {
        self.damage = 0.0;
        self.dead = false;
        self.dm = Damage::default();
        self.dents.clear();
        self.lost = [false; 4];
        self.fixed += 1;
    }

    /// 수평면 충격량. `n`은 이 차를 미는 방향. 접근 속도를 돌려준다.
    #[allow(clippy::too_many_arguments)]
    pub fn impulse(
        &mut self,
        rx: f64,
        rz: f64,
        nx: f64,
        nz: f64,
        e: f64,
        mu: f64,
        rnd: &mut dyn FnMut() -> f64,
    ) -> f64 {
        let wy = self.w[1];
        let vx = self.v[0] + wy * rz;
        let vz = self.v[2] - wy * rx;
        let vn = vx * nx + vz * nz;
        if vn >= 0.0 {
            return 0.0;
        }
        let rn = rz * nx - rx * nz;
        let im = 1.0 / self.m + rn * rn / self.iy;
        let j = -(1.0 + e) * vn / im;
        let tx = -nz;
        let tz = nx;
        let vt = vx * tx + vz * tz;
        let rt = rz * tx - rx * tz;
        let jt = m::clamp(-vt / (1.0 / self.m + rt * rt / self.iy), -mu * j, mu * j);
        let ix = nx * j + tx * jt;
        let iz = nz * j + tz * jt;
        self.v[0] += ix / self.m;
        self.v[2] += iz / self.m;
        self.w[1] += (rz * ix - rx * iz) / self.iy;
        let s = -vn;
        self.hit = m::max(self.hit, s);
        self.dent(rx, rz, nx, nz, s, vt, 1.0, rnd);
        s
    }

    /// 앞 방향 단위 벡터.
    pub fn forward(&self) -> [f64; 3] {
        [-self.r[2], -self.r[5], -self.r[8]]
    }
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// 부딪힐 수 있는 거리의 제곱. 원본의 차는 늘 34다.
pub(crate) fn near2(a: &Car, b: &Car) -> f64 {
    if a.kind.long() || b.kind.long() {
        let r = a.d.hl + b.d.hl + 0.6;
        r * r
    } else {
        34.0
    }
}

/// 차량 간 충돌 (OBB 분리축). 충돌 세기를 돌려준다. 순서에 의존한다.
pub fn collide(a: &mut Car, b: &mut Car, rnd: &mut dyn FnMut() -> f64) -> f64 {
    let dx = b.p[0] - a.p[0];
    let dz = b.p[2] - a.p[2];
    if dx * dx + dz * dz > near2(a, b) || m::abs(a.p[1] - b.p[1]) > 1.4 {
        return 0.0;
    }
    let (hl, hw, hl2, hw2) = (a.d.hl, a.d.hw, b.d.hl, b.d.hw);
    let cz = -0.1;
    let ax = [[a.r[0], a.r[6]], [a.r[2], a.r[8]]];
    let bx = [[b.r[0], b.r[6]], [b.r[2], b.r[8]]];
    let px = dx + (b.r[2] - a.r[2]) * cz;
    let pz = dz + (b.r[8] - a.r[8]) * cz;
    let mut best = 1e9;
    let mut nx = 0.0;
    let mut nz = 0.0;
    for [x, z] in [ax[0], ax[1], bx[0], bx[1]] {
        let l = m::hypot2(x, z);
        let ux = x / l;
        let uz = z / l;
        let d = px * ux + pz * uz;
        let ra =
            hw * m::abs(ax[0][0] * ux + ax[0][1] * uz) + hl * m::abs(ax[1][0] * ux + ax[1][1] * uz);
        let rb = hw2 * m::abs(bx[0][0] * ux + bx[0][1] * uz)
            + hl2 * m::abs(bx[1][0] * ux + bx[1][1] * uz);
        let o = ra + rb - m::abs(d);
        if o <= 0.0 {
            return 0.0;
        }
        if o < best {
            best = o;
            let s = if d > 0.0 { 1.0 } else { -1.0 };
            nx = ux * s;
            nz = uz * s;
        }
    }
    // 접점: 두 중심의 겹침 중앙 근사
    let ua = a.fsd == 1 && b.fsd != 1;
    let ub = b.fsd == 1 && a.fsd != 1;
    let ia = if ua { 0.0 } else { 1.0 / a.m };
    let ib = if ub { 0.0 } else { 1.0 / b.m };
    let cxp = a.p[0] + px * 0.5 + a.r[2] * cz;
    let czp = a.p[2] + pz * 0.5 + a.r[8] * cz;
    let ma = ia / (ia + ib);
    a.p[0] -= nx * best * ma;
    a.p[2] -= nz * best * ma;
    b.p[0] += nx * best * (1.0 - ma);
    b.p[2] += nz * best * (1.0 - ma);
    let rax = cxp - a.p[0];
    let raz = czp - a.p[2];
    let rbx = cxp - b.p[0];
    let rbz = czp - b.p[2];
    let vax = a.v[0] + a.w[1] * raz;
    let vaz = a.v[2] - a.w[1] * rax;
    let vbx = b.v[0] + b.w[1] * rbz;
    let vbz = b.v[2] - b.w[1] * rbx;
    let vn = (vbx - vax) * nx + (vbz - vaz) * nz;
    if vn >= 0.0 {
        return 0.0;
    }
    let ra = raz * nx - rax * nz;
    let rb = rbz * nx - rbx * nz;
    let j = -1.22 * vn
        / (ia
            + ib
            + (if ua { 0.0 } else { ra * ra / a.iy })
            + (if ub { 0.0 } else { rb * rb / b.iy }));
    let vt = (vbx - vax) * -nz + (vbz - vaz) * nx;
    let jt = m::clamp(-vt * 200.0, -0.2 * j, 0.2 * j);
    let ix = nx * j - nz * jt;
    let iz = nz * j + nx * jt;
    if !ua {
        a.v[0] -= ix / a.m;
        a.v[2] -= iz / a.m;
        a.w[1] -= (raz * ix - rax * iz) / a.iy * 0.55;
    }
    if !ub {
        b.v[0] += ix / b.m;
        b.v[2] += iz / b.m;
        b.w[1] += (rbz * ix - rbx * iz) / b.iy * 0.55;
    }
    let s = -vn;
    a.hit = m::max(a.hit, s);
    b.hit = m::max(b.hit, s);
    let k = if a.soft || b.soft { 0.3 } else { 0.8 };
    a.dent(rax, raz, -nx, -nz, s * k, vt, 0.0, rnd);
    b.dent(rbx, rbz, nx, nz, s * k, -vt, 0.0, rnd);
    if ua {
        smash(a, b, s, rnd);
    }
    if ub {
        smash(b, a, s, rnd);
    }
    s
}

/// fsd1에 받힌 차: 옆으로 튕겨 날아가며 크게 부서진다.
fn smash(a: &Car, b: &mut Car, s: f64, rnd: &mut dyn FnMut() -> f64) {
    if s < 3.0 || b.far {
        return;
    }
    let r = a.r;
    let sd = m::or(
        m::sign((b.p[0] - a.p[0]) * r[0] + (b.p[2] - a.p[2]) * r[6]),
        1.0,
    );
    let k = m::min(1.0, s / 26.0);
    let q = sd * (3.0 + s * 0.38);
    b.v[0] += r[0] * q;
    b.v[2] += r[6] * q;
    b.v[1] += m::min(7.5, s * 0.16);
    b.w[1] += sd * (1.5 + 5.0 * k);
    b.w[2] -= sd * 3.4 * k;
    b.w[0] += 1.6 * k;
    b.asleep = false;
    b.hit = m::max(b.hit, s);
    if b.god || m::truthy(b.spec.cheat) {
        return;
    }
    let dm = &mut b.dm;
    for o in [&mut dm.f, &mut dm.r, &mut dm.l, &mut dm.k] {
        *o = m::min(1.0, *o + (0.16 + 0.55 * k) * (0.7 + 0.6 * rnd()));
    }
    dm.e = m::min(1.0, dm.e + if s > 9.0 { 1.0 } else { 0.35 });
    b.damage = m::max_of([dm.f, dm.r, dm.l, dm.k, dm.e]);
    b.smashed = true;
}
