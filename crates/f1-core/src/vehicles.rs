//! 차량 제원표(`physics.js`의 `VEH`, `SPEC`, `TYRES`, `GRIPS`, `FSD`)와
//! `ui.js`의 순수 로직(차량 목록, 성능 조절, 주행 보조, 기본 설정).
//!
//! 표 자체는 바뀌지 않는다. 원본이 실행 중에 바꾸던 값(접지력 단계 `GP`,
//! 차량 이름 `VEH[k].name`)은 [`crate::physics::PhysicsContext`]에 둔다.

use std::sync::OnceLock;

use crate::physics::m;

macro_rules! spec_struct {
    (req { $($r:ident : $rk:literal),* } opt { $($o:ident : $ok:literal),* }) => {
        /// 원본 `car.spec`. `Option`은 원본에서 없을 수 있는 속성이다.
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub struct Spec {
            $(pub $r: f64,)*
            $(pub $o: Option<f64>,)*
        }

        /// 일부 속성만 덮어쓰는 객체 (`{ ...SPEC, ...patch }`).
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub struct SpecPatch {
            $(pub $r: Option<f64>,)*
            $(pub $o: Option<f64>,)*
        }

        impl SpecPatch {
            pub const EMPTY: SpecPatch = SpecPatch { $($r: None,)* $($o: None,)* };

            /// `{ ...self, ...over }`
            pub fn merged(mut self, over: &SpecPatch) -> SpecPatch {
                $(if over.$r.is_some() { self.$r = over.$r; })*
                $(if over.$o.is_some() { self.$o = over.$o; })*
                self
            }

            /// 원본 속성 이름으로 값을 넣는다. 모르는 이름이면 `false`.
            pub fn set(&mut self, key: &str, value: f64) -> bool {
                match key {
                    $($rk => self.$r = Some(value),)*
                    $($ok => self.$o = Some(value),)*
                    _ => return false,
                }
                true
            }

            /// 원본 속성 이름으로 값을 읽는다.
            pub fn get(&self, key: &str) -> Option<f64> {
                match key {
                    $($rk => self.$r,)*
                    $($ok => self.$o,)*
                    _ => None,
                }
            }
        }

        impl Spec {
            /// `{ ...self, ...over }`
            pub fn apply(&mut self, over: &SpecPatch) {
                $(if let Some(v) = over.$r { self.$r = v; })*
                $(if over.$o.is_some() { self.$o = over.$o; })*
            }

            /// 원본 속성 이름으로 값을 읽는다.
            pub fn get(&self, key: &str) -> Option<f64> {
                match key {
                    $($rk => Some(self.$r),)*
                    $($ok => self.$o,)*
                    _ => None,
                }
            }

            /// 모든 속성을 덮어쓰는 patch로 바꾼다.
            pub fn to_patch(&self) -> SpecPatch {
                SpecPatch { $($r: Some(self.$r),)* $($o: self.$o,)* }
            }
        }
    };
}

spec_struct!(
    req {
        ice: "ice", mgu: "mgu", battery: "battery", harvest: "harvest", mass: "mass",
        grip: "grip", cla: "cla", cda: "cda", aero_bal: "aeroBal", active_aero: "activeAero",
        brake: "brake", bias: "bias", spring_f: "springF", spring_r: "springR", arb_f: "arbF",
        arb_r: "arbR", ride: "ride", diff: "diff", final_drive: "final", lock: "lock",
        cheat: "cheat", awd: "awd"
    }
    opt {
        ai_use: "aiUse", roll: "roll", hcg: "hcg", gmax: "gmax", tq: "tq", mx: "mx",
        eff: "eff", gk: "gk", off: "off", off_g: "offG", sim_k: "simK", sim_df: "simDf",
        sim_l: "simL", df_max: "dfMax", vmx: "vmx", pa: "pa", pb: "pb", pa_k: "paK",
        traction: "traction"
    }
);

/// 2026 규정 기준 기본값 (`SPEC`).
pub const SPEC: Spec = Spec {
    ice: 400.0,
    mgu: 350.0,
    battery: 4.0,
    harvest: 350.0,
    mass: 778.0,
    grip: 1.0,
    cla: 4.5,
    cda: 1.3,
    aero_bal: 0.447,
    active_aero: 1.0,
    brake: 1.0,
    bias: 0.585,
    spring_f: 1.0,
    spring_r: 1.0,
    arb_f: 1.0,
    arb_r: 1.0,
    ride: 1.0,
    diff: 0.45,
    final_drive: 1.0,
    lock: 17.0,
    cheat: 0.0,
    awd: 0.0,
    ai_use: None,
    roll: None,
    hcg: None,
    gmax: None,
    tq: None,
    mx: None,
    eff: None,
    gk: None,
    off: None,
    off_g: None,
    sim_k: None,
    sim_df: None,
    sim_l: None,
    df_max: None,
    vmx: None,
    pa: None,
    pb: None,
    pa_k: None,
    traction: None,
};

/// 'ㅇㅇㅇㅇ' 사기차 (`CHEAT`).
pub const CHEAT: SpecPatch = SpecPatch {
    cheat: Some(1.0),
    ice: Some(5200.0),
    mgu: Some(1600.0),
    battery: Some(99.0),
    mass: Some(640.0),
    grip: Some(3.1),
    cla: Some(10.0),
    cda: Some(0.42),
    brake: Some(3.2),
    hcg: Some(0.1),
    final_drive: Some(2.6),
    spring_f: Some(3.4),
    spring_r: Some(3.4),
    arb_f: Some(3.0),
    arb_r: Some(3.0),
    lock: Some(20.0),
    diff: Some(0.7),
    aero_bal: Some(0.45),
    ..SpecPatch::EMPTY
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TyreId {
    #[default]
    Soft,
    Medium,
    Hard,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Compound {
    pub id: &'static str,
    pub name: &'static str,
    pub col: &'static str,
    pub mu: f64,
    pub wear: f64,
    pub t: f64,
}

/// `TYRES`
pub static TYRES: [Compound; 3] = [
    Compound {
        id: "soft",
        name: "소프트",
        col: "#e8332a",
        mu: 1.0,
        wear: 1.7,
        t: 95.0,
    },
    Compound {
        id: "medium",
        name: "미디엄",
        col: "#f2c521",
        mu: 0.982,
        wear: 1.0,
        t: 100.0,
    },
    Compound {
        id: "hard",
        name: "하드",
        col: "#f1f1f1",
        mu: 0.965,
        wear: 0.62,
        t: 105.0,
    },
];

impl TyreId {
    pub const ALL: [TyreId; 3] = [TyreId::Soft, TyreId::Medium, TyreId::Hard];

    pub fn compound(self) -> &'static Compound {
        &TYRES[self as usize]
    }

    pub fn from_key(key: &str) -> Option<TyreId> {
        TyreId::ALL.into_iter().find(|t| t.compound().id == key)
    }

    pub fn key(self) -> &'static str {
        self.compound().id
    }
}

/// 접지력 단계 (`GRIPS`의 한 항목).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grip {
    pub name: &'static str,
    pub lat: f64,
    pub brk: f64,
    pub hold: f64,
    pub esc: f64,
    pub off: f64,
}

pub const GRIP_REAL: Grip = Grip {
    name: "사실적",
    lat: 1.0,
    brk: 1.0,
    hold: 0.0,
    esc: 0.0,
    off: 0.0,
};
pub const GRIP_HIGH: Grip = Grip {
    name: "높음",
    lat: 1.32,
    brk: 1.25,
    hold: 0.6,
    esc: 1.0,
    off: 0.17,
};
pub const GRIP_MAX: Grip = Grip {
    name: "최고",
    lat: 1.7,
    brk: 1.5,
    hold: 0.85,
    esc: 1.3,
    off: 0.3,
};

/// `GRIPS`의 키 순서.
pub const GRIP_KEYS: [&str; 3] = ["real", "high", "max"];

impl Grip {
    /// `GRIPS[k] || GRIPS.high`
    pub fn from_key(key: &str) -> Grip {
        match key {
            "real" => GRIP_REAL,
            "max" => GRIP_MAX,
            _ => GRIP_HIGH,
        }
    }
}

impl Default for Grip {
    fn default() -> Self {
        GRIP_HIGH
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VehicleId {
    #[default]
    F1,
    Gt,
    Suv,
    Tow,
    Hk731,
    Sky,
    Sedan,
    Hook,
    Rally,
    Dune,
    Monster,
    Silver,
    Alpen,
    Verm,
    Nero,
    Stella,
    Hyper,
    Volt,
    // 도시에서만 만나는 차. 메뉴와 기록에는 없다
    Van,
    Bus,
    Truck,
}

impl VehicleId {
    /// `VEH`의 키 순서.
    pub const ALL: [VehicleId; 18] = [
        VehicleId::F1,
        VehicleId::Gt,
        VehicleId::Suv,
        VehicleId::Tow,
        VehicleId::Hk731,
        VehicleId::Sky,
        VehicleId::Sedan,
        VehicleId::Hook,
        VehicleId::Rally,
        VehicleId::Dune,
        VehicleId::Monster,
        VehicleId::Silver,
        VehicleId::Alpen,
        VehicleId::Verm,
        VehicleId::Nero,
        VehicleId::Stella,
        VehicleId::Hyper,
        VehicleId::Volt,
    ];

    pub fn key(self) -> &'static str {
        match self {
            VehicleId::F1 => "f1",
            VehicleId::Gt => "gt",
            VehicleId::Suv => "suv",
            VehicleId::Tow => "tow",
            VehicleId::Hk731 => "hk731",
            VehicleId::Sky => "sky",
            VehicleId::Sedan => "sedan",
            VehicleId::Hook => "hook",
            VehicleId::Rally => "rally",
            VehicleId::Dune => "dune",
            VehicleId::Monster => "monster",
            VehicleId::Silver => "silver",
            VehicleId::Alpen => "alpen",
            VehicleId::Verm => "verm",
            VehicleId::Nero => "nero",
            VehicleId::Stella => "stella",
            VehicleId::Hyper => "hyper",
            VehicleId::Volt => "volt",
            VehicleId::Van => "van",
            VehicleId::Bus => "bus",
            VehicleId::Truck => "truck",
        }
    }

    pub fn from_key(key: &str) -> Option<VehicleId> {
        VehicleId::ALL.into_iter().find(|v| v.key() == key)
    }

    /// 원본의 충돌 거리보다 긴 차.
    pub fn long(self) -> bool {
        matches!(self, VehicleId::Bus | VehicleId::Truck)
    }

    pub fn def(self) -> &'static VehicleDef {
        &vehicles()[self as usize]
    }
}

/// `shape`. 없으면 [`Shape::Ice`] (F1 토크 곡선).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    #[default]
    Ice,
    Turbo,
    Na,
    Ev,
}

/// 전기 추진기 (`push`). `fix`는 자율주행이 만든 추진기에만 참이다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Push {
    pub v0: f64,
    pub a: f64,
    pub b: f64,
    pub vt: f64,
    pub fix: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fly {
    pub t: f64,
    pub cd: f64,
}

/// `VEH`의 한 항목. 길이 m, 힘 N.
#[derive(Debug, Clone, PartialEq)]
pub struct VehicleDef {
    pub id: VehicleId,
    pub name: &'static str,
    pub tag: &'static str,
    pub desc: Option<&'static str>,
    pub ps: Option<f64>,
    pub a: f64,
    pub b: f64,
    pub tf: f64,
    pub tr: f64,
    pub rw: f64,
    pub hcg: f64,
    pub hr: f64,
    pub kf: f64,
    pub kr: f64,
    pub arf: f64,
    pub arr: f64,
    pub gears: [f64; 9],
    pub red: f64,
    pub up: f64,
    pub idle: f64,
    pub awd: bool,
    pub drv: Option<&'static str>,
    pub hl: f64,
    pub hw: f64,
    pub cz: f64,
    pub floor: [f64; 2],
    /// 충돌 외곽점 `[x, z]`.
    pub hull: Vec<[f64; 2]>,
    pub seat: [f64; 3],
    pub door: f64,
    pub eng: Option<f64>,
    pub vlim: Option<f64>,
    pub shape: Shape,
    pub snd: Option<&'static str>,
    /// 견인 고리 위치 `[y, z]` 앞과 뒤.
    pub hook: Option<[[f64; 2]; 2]>,
    pub armor: Option<f64>,
    pub push: Option<Push>,
    pub fly: Option<Fly>,
    pub trav: Option<f64>,
    pub real: Option<[f64; 3]>,
    pub spec: SpecPatch,
    /// 원본은 모든 차에 `auto = 1`을 넣는다 (자율주행 허용).
    pub auto: bool,
}

fn blank(id: VehicleId) -> VehicleDef {
    VehicleDef {
        id,
        name: "",
        tag: "",
        desc: None,
        ps: None,
        a: 0.0,
        b: 0.0,
        tf: 0.0,
        tr: 0.0,
        rw: 0.0,
        hcg: 0.0,
        hr: 0.0,
        kf: 0.0,
        kr: 0.0,
        arf: 0.0,
        arr: 0.0,
        gears: [0.0; 9],
        red: 0.0,
        up: 0.0,
        idle: 0.0,
        awd: false,
        drv: None,
        hl: 0.0,
        hw: 0.0,
        cz: 0.0,
        floor: [0.0; 2],
        hull: Vec::new(),
        seat: [0.0; 3],
        door: 0.0,
        eng: None,
        vlim: None,
        shape: Shape::Ice,
        snd: None,
        hook: None,
        armor: None,
        push: None,
        fly: None,
        trav: None,
        real: None,
        spec: SpecPatch::EMPTY,
        auto: true,
    }
}

/// 기어별 1000rpm당 km/h. 2026 예선 텔레메트리에서 역산.
pub const GEAR: [f64; 9] = [0.0, 8.4, 10.7, 13.05, 15.7, 18.45, 21.5, 24.7, 28.0];

/// 1단~최고단 속도(km/h, 레드라인)로 기어비 구성 (`gr`).
fn gr(n: u32, v1: f64, vn: f64, red: f64) -> [f64; 9] {
    let mut o = [0.0; 9];
    let nf = f64::from(n);
    for (i, slot) in o.iter_mut().enumerate().skip(1) {
        let t = m::min(i as f64, nf) - 1.0;
        *slot = v1 * m::pow(vn / v1, m::pow(t / (nf - 1.0), 0.86)) / red * 1000.0;
    }
    if n > 8 {
        for (i, slot) in o.iter_mut().enumerate().skip(1) {
            *slot = v1 * m::pow(vn / v1, m::pow((i as f64 - 1.0) / 7.0, 0.86)) / red * 1000.0;
        }
    }
    o
}

/// 1단 고정 기어 (`[0, ...Array(8).fill(v)]`).
fn single(v: f64) -> [f64; 9] {
    let mut o = [v; 9];
    o[0] = 0.0;
    o
}

/// `road()`: 로드카 공통 기본값. 0인 값과 빈 목록은 "없음"이다.
fn road(mut d: VehicleDef) -> VehicleDef {
    let mass = d.spec.mass.expect("road car mass");
    let grip = d.spec.grip.expect("road car grip");
    let k = mass / 4.0 * 9.81;
    d.kf = m::or(d.kf, k / 0.052);
    d.kr = m::or(d.kr, k / 0.05);
    d.idle = 900.0;
    if d.floor == [0.0; 2] {
        d.floor = [-1.4, 1.4];
    }
    if d.hull.is_empty() {
        d.hull = vec![
            [-d.hw, -d.hl],
            [d.hw, -d.hl],
            [-d.hw, 0.0],
            [d.hw, 0.0],
            [-d.hw, d.hl],
            [d.hw, d.hl],
        ];
    }
    if d.seat == [0.0; 3] {
        d.seat = [-0.38, 0.0, 0.15];
    }
    d.door = m::or(d.door, d.hw + 0.8);
    d.arf = m::or(d.arf, d.kf * 0.62);
    d.arr = m::or(d.arr, d.kr * 0.42);
    let mut spec = SpecPatch {
        mgu: Some(0.0),
        battery: Some(1.0),
        active_aero: Some(0.0),
        diff: Some(0.4),
        awd: Some(if d.awd { 1.0 } else { 0.0 }),
        eff: Some(0.87),
        gk: Some(0.925),
        traction: Some(m::min(0.9, (d.a + 0.95 * d.hcg) / (d.a + d.b))),
        ..SpecPatch::EMPTY
    }
    .merged(&d.spec);
    spec.brake = Some(mass * 12.6 * grip / 0.72 / (30500.0 * 0.62));
    d.spec = spec;
    d
}

macro_rules! patch {
    ($($k:ident : $v:expr),* $(,)?) => {
        SpecPatch { $($k: Some($v),)* ..SpecPatch::EMPTY }
    };
}

/// 차량 18대의 제원 (`VEH`).
pub fn vehicles() -> &'static [VehicleDef; 21] {
    static TABLE: OnceLock<[VehicleDef; 21]> = OnceLock::new();
    TABLE.get_or_init(build_table)
}

fn build_table() -> [VehicleDef; 21] {
    use VehicleId as V;
    let f1 = VehicleDef {
        name: "F1. 머신",
        tag: "2026 규정 포뮬러 원",
        a: 1.85,
        b: 1.55,
        tf: 1.62,
        tr: 1.52,
        rw: 0.355,
        hcg: 0.29,
        hr: 0.035,
        kf: 190e3,
        kr: 175e3,
        arf: 120e3,
        arr: 115e3,
        gears: GEAR,
        red: 12600.0,
        up: 11750.0,
        idle: 4500.0,
        hl: 2.62,
        hw: 0.93,
        cz: -0.2,
        floor: [-1.05, 1.5],
        hull: vec![
            [-0.95, -3.0],
            [0.95, -3.0],
            [-0.95, -1.5],
            [0.95, -1.5],
            [-0.95, 1.9],
            [0.95, 1.9],
            [-0.5, 2.45],
            [0.5, 2.45],
        ],
        seat: [0.0, 0.02, 0.02],
        door: 1.5,
        ..blank(V::F1)
    };
    let gt = VehicleDef {
        eng: Some(-1.0),
        vlim: Some(322.0),
        name: "세이프티카.",
        tag: "서킷 안전 차량",
        a: 1.38,
        b: 1.27,
        tf: 1.68,
        tr: 1.66,
        rw: 0.345,
        hcg: 0.46,
        hr: 0.12,
        kf: 82e3,
        kr: 88e3,
        arf: 60e3,
        arr: 34e3,
        gears: [0.0, 9.87, 15.24, 21.04, 27.48, 34.78, 42.4, 50.45, 50.45],
        red: 7400.0,
        up: 7000.0,
        idle: 900.0,
        hl: 2.32,
        hw: 0.98,
        cz: 0.02,
        floor: [-1.5, 1.6],
        hull: vec![
            [-0.95, -2.3],
            [0.95, -2.3],
            [-0.98, 0.0],
            [0.98, 0.0],
            [-0.95, 2.28],
            [0.95, 2.28],
        ],
        seat: [-0.38, 0.02, 0.22],
        door: 1.75,
        spec: patch!(ai_use: 0.96, roll: 0.42, hcg: 0.27, ice: 500.0, mgu: 0.0, battery: 1.0, mass: 1420.0, grip: 0.92, cla: 1.7, cda: 0.63, aero_bal: 0.4, active_aero: 0.0, brake: 1.13, bias: 0.63, lock: 34.0, diff: 0.35),
        ..blank(V::Gt)
    };
    let suv = VehicleDef {
        eng: Some(-1.0),
        vlim: Some(228.0),
        name: "마셜. 4x4",
        tag: "진행 요원 차량",
        a: 1.42,
        b: 1.38,
        tf: 1.66,
        tr: 1.66,
        rw: 0.39,
        hcg: 0.68,
        hr: 0.24,
        kf: 62e3,
        kr: 66e3,
        arf: 52e3,
        arr: 26e3,
        gears: [0.0, 10.8, 17.4, 25.2, 34.8, 45.6, 55.2, 55.2, 55.2],
        red: 6200.0,
        up: 5800.0,
        idle: 800.0,
        awd: true,
        hl: 2.38,
        hw: 1.0,
        cz: 0.0,
        floor: [-1.7, 1.7],
        hull: vec![
            [-0.98, -2.35],
            [0.98, -2.35],
            [-1.0, 0.0],
            [1.0, 0.0],
            [-0.98, 2.35],
            [0.98, 2.35],
        ],
        seat: [-0.4, 0.28, 0.2],
        door: 1.85,
        spec: patch!(roll: 0.3, hcg: 0.42, ai_use: 0.86, awd: 1.0, ice: 345.0, mgu: 0.0, battery: 1.0, mass: 1800.0, grip: 0.76, cla: 0.9, cda: 0.8, aero_bal: 0.4, active_aero: 0.0, brake: 1.24, bias: 0.62, lock: 36.0, diff: 0.3, gmax: 1.15),
        ..blank(V::Suv)
    };
    let tow = VehicleDef {
        hook: Some([[0.55, -4.16], [1.42, 3.95]]),
        eng: Some(-1.0),
        vlim: Some(125.0),
        name: "견인차.",
        tag: "사고 차량 운반 트럭",
        a: 2.9,
        b: 1.95,
        tf: 2.02,
        tr: 1.9,
        rw: 0.46,
        hcg: 1.02,
        hr: 0.3,
        kf: 260e3,
        kr: 300e3,
        arf: 160e3,
        arr: 90e3,
        gears: [0.0, 6.0, 10.0, 15.0, 21.0, 28.0, 35.0, 42.0, 42.0],
        red: 2900.0,
        up: 2600.0,
        idle: 650.0,
        hl: 4.15,
        hw: 1.2,
        cz: 0.0,
        floor: [-2.6, 2.6],
        hull: vec![
            [-1.15, -4.1],
            [1.15, -4.1],
            [-1.2, 0.0],
            [1.2, 0.0],
            [-1.15, 4.1],
            [1.15, 4.1],
        ],
        seat: [-0.55, 0.75, -3.0],
        door: 2.1,
        spec: patch!(ice: 290.0, mgu: 0.0, battery: 1.0, mass: 8400.0, grip: 0.5, cla: 0.0, cda: 4.6, aero_bal: 0.4, active_aero: 0.0, brake: 1.15, bias: 0.6, lock: 38.0, diff: 0.3, gmax: 1.12),
        ..blank(V::Tow)
    };
    let hk731 = road(VehicleDef {
        vlim: Some(621.0),
        name: "현규현규. 731",
        tag: "2,300마력 최강 하이퍼카",
        desc: Some("미드십 V8 트윈터보, 사륜, 초고다운포스"),
        ps: Some(2300.0),
        a: 1.52,
        b: 1.28,
        tf: 1.72,
        tr: 1.70,
        rw: 0.355,
        hcg: 0.34,
        hr: 0.07,
        gears: gr(8, 128.0, 655.0, 8600.0),
        red: 8600.0,
        up: 8350.0,
        awd: true,
        drv: Some("사륜"),
        hl: 2.5,
        hw: 1.03,
        shape: Shape::Turbo,
        snd: Some("v8r"),
        kf: 260e3,
        kr: 270e3,
        arf: 240e3,
        arr: 190e3,
        spec: patch!(mx: 1.0, ice: 1692.0, mass: 1240.0, grip: 2.75, eff: 0.97, gk: 0.80, cla: 8.6, cda: 0.47, aero_bal: 0.42, bias: 0.56, lock: 26.0, hcg: 0.15, tq: 3.75, gmax: 1.25),
        real: Some([0.7, 1.7, 620.0]),
        ..blank(V::Hk731)
    });
    let sky = road(VehicleDef {
        vlim: Some(1500.0),
        name: "스카이볼트. 로드스터",
        tag: "하늘을 나는 전기 로드스터",
        desc: Some("전기 추진기, 사륜, 10초 비행 스킬"),
        ps: Some(55000.0),
        a: 1.42,
        b: 1.30,
        tf: 1.70,
        tr: 1.69,
        rw: 0.355,
        hcg: 0.34,
        hr: 0.075,
        gears: single(73.6),
        red: 21000.0,
        up: 99999.0,
        awd: true,
        drv: Some("사륜"),
        hl: 2.3,
        hw: 1.0,
        shape: Shape::Ev,
        snd: Some("ev"),
        kf: 260e3,
        kr: 270e3,
        arf: 240e3,
        arr: 190e3,
        armor: Some(0.4),
        push: Some(Push {
            v0: 27.9,
            a: 95.0,
            b: 65.0,
            vt: 1500.0 / 3.6,
            fix: false,
        }),
        fly: Some(Fly { t: 10.0, cd: 10.0 }),
        spec: patch!(mx: 1.0, ice: 40450.0, mass: 1250.0, grip: 4.0, off_g: 0.22, sim_k: 0.45, sim_df: 7.0, sim_l: 1.32, roll: 0.16, eff: 0.97, gk: 0.8, cla: 7.5, cda: 0.2, aero_bal: 0.42, bias: 0.56, lock: 27.0, hcg: 0.15, tq: 1.2, gmax: 1.7, df_max: 14.0, vmx: 417.0, ai_use: 0.8, pa: 95.0, pb: 65.0),
        real: Some([0.01, 0.33, 1500.0]),
        ..blank(V::Sky)
    });
    let sedan = road(VehicleDef {
        eng: Some(-1.0),
        vlim: Some(238.0),
        name: "누리. E3 세단",
        tag: "평범한 전기 세단",
        desc: Some("단일 모터 후륜구동 전기 세단"),
        ps: Some(380.0),
        a: 1.45,
        b: 1.43,
        tf: 1.58,
        tr: 1.58,
        rw: 0.335,
        hcg: 0.47,
        hr: 0.14,
        gears: single(12.31),
        red: 20000.0,
        up: 99999.0,
        drv: Some("후륜"),
        hl: 2.36,
        hw: 0.93,
        shape: Shape::Ev,
        snd: Some("ev"),
        spec: patch!(roll: 0.42, hcg: 0.26, mx: 0.88, ice: 280.0, mass: 1490.0, grip: 1.03, eff: 0.93, cla: 1.4, cda: 0.46, aero_bal: 0.42, bias: 0.6, lock: 34.0, tq: 0.5, gmax: 1.18),
        real: Some([4.3, 12.4, 238.0]),
        ..blank(V::Sedan)
    });
    let hook = road(VehicleDef {
        vlim: Some(262.0),
        name: "견인차. 헤비 훅 3000",
        tag: "달리는 차도 끌어오는 3톤 견인차",
        desc: Some("발사식 고리, 강철 견인줄 80m, 강력 윈치"),
        ps: Some(1200.0),
        a: 1.72,
        b: 1.68,
        tf: 1.80,
        tr: 1.80,
        rw: 0.45,
        hcg: 0.8,
        hr: 0.26,
        gears: gr(8, 42.0, 280.0, 6400.0),
        red: 6400.0,
        up: 6200.0,
        awd: true,
        drv: Some("사륜"),
        hl: 3.1,
        hw: 1.12,
        seat: [-0.45, 0.55, -0.55],
        shape: Shape::Turbo,
        snd: Some("v8"),
        hook: Some([[0.62, -3.12], [2.02, 2.95]]),
        spec: patch!(roll: 0.32, hcg: 0.4, mx: 1.0, ice: 880.0, mass: 3000.0, grip: 1.02, cla: 1.5, cda: 1.35, aero_bal: 0.42, bias: 0.58, lock: 37.0),
        real: Some([3.2, 9.0, 262.0]),
        ..blank(V::Hook)
    });
    let rally = road(VehicleDef {
        vlim: Some(232.0),
        name: "한울. 랠리 420",
        tag: "한국 사륜 랠리카",
        desc: Some("터보 사륜 랠리 해치백, 점프 서스펜션"),
        ps: Some(420.0),
        a: 1.30,
        b: 1.28,
        tf: 1.64,
        tr: 1.64,
        rw: 0.345,
        hcg: 0.5,
        hr: 0.19,
        trav: Some(0.2),
        gears: gr(6, 62.0, 240.0, 7600.0),
        red: 7600.0,
        up: 7300.0,
        awd: true,
        drv: Some("사륜"),
        hl: 2.06,
        hw: 0.94,
        shape: Shape::Turbo,
        snd: Some("i4"),
        kf: 36e3,
        kr: 36e3,
        arf: 20e3,
        arr: 17e3,
        spec: patch!(off: 1.0, roll: 0.4, hcg: 0.3, mx: 1.0, ice: 309.0, mass: 1230.0, grip: 1.16, cla: 1.5, cda: 0.72, aero_bal: 0.42, bias: 0.57, lock: 40.0, diff: 0.6, tq: 1.15, gmax: 1.3),
        real: Some([2.8, 11.5, 232.0]),
        ..blank(V::Rally)
    });
    let dune = road(VehicleDef {
        vlim: Some(224.0),
        name: "사막여우. 버기 750",
        tag: "미국식 사막 트로피 버기",
        desc: Some("V8 미드십 사륜, 80cm 서스펜션"),
        ps: Some(750.0),
        a: 1.62,
        b: 1.42,
        tf: 1.98,
        tr: 1.98,
        rw: 0.47,
        hcg: 0.78,
        hr: 0.42,
        trav: Some(0.42),
        gears: gr(6, 58.0, 232.0, 7200.0),
        red: 7200.0,
        up: 6950.0,
        awd: true,
        drv: Some("사륜"),
        hl: 2.35,
        hw: 1.08,
        seat: [-0.38, 0.28, 0.1],
        shape: Shape::Na,
        snd: Some("v8"),
        kf: 25e3,
        kr: 27e3,
        arf: 15e3,
        arr: 12e3,
        spec: patch!(off: 1.0, roll: 0.32, hcg: 0.42, mx: 1.0, ice: 552.0, mass: 1720.0, grip: 1.12, cla: 0.9, cda: 1.05, aero_bal: 0.42, bias: 0.57, lock: 38.0, diff: 0.6, gmax: 1.28),
        real: Some([3.0, 10.5, 224.0]),
        ..blank(V::Dune)
    });
    let monster = road(VehicleDef {
        vlim: Some(172.0),
        name: "천둥. 몬스터 1500",
        tag: "초대형 바퀴 몬스터 트럭",
        desc: Some("1.7m 바퀴, 슈퍼차저 V8, 사륜"),
        ps: Some(1500.0),
        a: 1.68,
        b: 1.68,
        tf: 2.56,
        tr: 2.56,
        rw: 0.84,
        hcg: 1.5,
        hr: 0.95,
        trav: Some(0.5),
        gears: gr(4, 52.0, 180.0, 7000.0),
        red: 7000.0,
        up: 6750.0,
        awd: true,
        drv: Some("사륜"),
        hl: 2.62,
        hw: 1.62,
        seat: [-0.42, 0.8, -0.2],
        door: 2.5,
        floor: [-1.5, 1.5],
        shape: Shape::Turbo,
        snd: Some("v8r"),
        kf: 62e3,
        kr: 62e3,
        arf: 46e3,
        arr: 40e3,
        spec: patch!(off: 1.0, roll: 0.2, hcg: 0.82, mx: 1.0, ice: 1103.0, mass: 4700.0, grip: 1.12, cla: 0.5, cda: 2.9, aero_bal: 0.42, bias: 0.54, lock: 36.0, diff: 0.7, gmax: 1.2),
        real: Some([3.2, 0.0, 172.0]),
        ..blank(V::Monster)
    });
    let silver = road(VehicleDef {
        eng: Some(-1.0),
        vlim: Some(340.0),
        name: "실버혼. GT 816",
        tag: "독일 그랜드 투어러",
        desc: Some("V8 트윈터보 하이브리드 쿠페"),
        ps: Some(816.0),
        a: 1.40,
        b: 1.30,
        tf: 1.68,
        tr: 1.68,
        rw: 0.355,
        hcg: 0.47,
        hr: 0.115,
        gears: gr(9, 64.0, 345.0, 7000.0),
        red: 7000.0,
        up: 6750.0,
        awd: true,
        drv: Some("사륜"),
        hl: 2.36,
        hw: 0.99,
        shape: Shape::Turbo,
        snd: Some("v8"),
        spec: patch!(roll: 0.42, hcg: 0.26, mx: 1.0, ice: 600.0, mass: 1860.0, grip: 1.11, cla: 1.7, cda: 0.63, aero_bal: 0.42, brake: 1.12, bias: 0.61, lock: 33.0),
        real: Some([2.3, 7.0, 340.0]),
        ..blank(V::Silver)
    });
    let alpen = road(VehicleDef {
        eng: Some(-1.0),
        vlim: Some(332.0),
        name: "알펜. CS 550",
        tag: "독일 스포츠 쿠페",
        desc: Some("직렬 6기통 트윈터보 쿠페"),
        ps: Some(550.0),
        a: 1.40,
        b: 1.457,
        tf: 1.62,
        tr: 1.61,
        rw: 0.345,
        hcg: 0.47,
        hr: 0.115,
        gears: gr(8, 61.0, 357.0, 7200.0),
        red: 7200.0,
        up: 6950.0,
        drv: Some("후륜"),
        hl: 2.4,
        hw: 0.96,
        shape: Shape::Turbo,
        snd: Some("i6"),
        spec: patch!(roll: 0.42, hcg: 0.26, mx: 0.98, ice: 405.0, mass: 1430.0, grip: 1.11, cla: 2.0, cda: 0.59, aero_bal: 0.42, brake: 0.98, bias: 0.61, lock: 35.0),
        real: Some([2.4, 8.1, 332.0]),
        ..blank(V::Alpen)
    });
    let verm = road(VehicleDef {
        vlim: Some(350.0),
        name: "베르멜. V6 830",
        tag: "이탈리아 V6 미드십",
        desc: Some("미드십 V6 하이브리드"),
        ps: Some(830.0),
        a: 1.53,
        b: 1.07,
        tf: 1.665,
        tr: 1.632,
        rw: 0.345,
        hcg: 0.43,
        hr: 0.105,
        gears: gr(8, 76.0, 356.0, 8500.0),
        red: 8500.0,
        up: 8250.0,
        drv: Some("후륜"),
        hl: 2.29,
        hw: 0.98,
        shape: Shape::Turbo,
        snd: Some("v6"),
        spec: patch!(roll: 0.42, hcg: 0.26, mx: 0.91, ice: 610.0, mass: 1455.0, grip: 1.08, cla: 2.15, cda: 0.71, aero_bal: 0.42, brake: 1.02, bias: 0.58, lock: 33.0),
        real: Some([2.2, 6.0, 350.0]),
        ..blank(V::Verm)
    });
    let nero = road(VehicleDef {
        vlim: Some(366.0),
        name: "네로. V12 1015",
        tag: "이탈리아 V12 슈퍼카",
        desc: Some("미드십 자연흡기 V12 하이브리드"),
        ps: Some(1015.0),
        a: 1.56,
        b: 1.22,
        tf: 1.72,
        tr: 1.70,
        rw: 0.355,
        hcg: 0.42,
        hr: 0.105,
        gears: gr(8, 80.0, 376.0, 9500.0),
        red: 9500.0,
        up: 9250.0,
        awd: true,
        drv: Some("사륜"),
        hl: 2.48,
        hw: 1.02,
        shape: Shape::Na,
        snd: Some("v12"),
        spec: patch!(ai_use: 0.98, roll: 0.42, hcg: 0.26, mx: 0.97, ice: 747.0, mass: 1730.0, grip: 1.09, cla: 1.8, cda: 0.72, aero_bal: 0.42, brake: 1.12, bias: 0.59, lock: 33.0),
        real: Some([2.2, 5.7, 366.0]),
        ..blank(V::Nero)
    });
    let stella = road(VehicleDef {
        vlim: Some(326.0),
        name: "스텔라. RS 525",
        tag: "독일 리어엔진 트랙카",
        desc: Some("리어 엔진 자연흡기 수평대향 6기통"),
        ps: Some(525.0),
        a: 1.52,
        b: 0.937,
        tf: 1.63,
        tr: 1.582,
        rw: 0.352,
        hcg: 0.43,
        hr: 0.1,
        gears: gr(7, 87.0, 329.0, 9000.0),
        red: 9000.0,
        up: 8800.0,
        drv: Some("후륜"),
        hl: 2.29,
        hw: 0.95,
        shape: Shape::Na,
        snd: Some("f6"),
        spec: patch!(roll: 0.42, hcg: 0.26, mx: 0.8, ice: 386.0, mass: 1305.0, grip: 1.11, cla: 3.4, cda: 0.75, aero_bal: 0.36, brake: 1.02, bias: 0.58, lock: 34.0, active_aero: 0.0),
        real: Some([2.4, 8.1, 320.0]),
        ..blank(V::Stella)
    });
    let hyper = road(VehicleDef {
        vlim: Some(352.0),
        name: "한울. H-01",
        tag: "한국 르망 하이퍼카",
        desc: Some("LMDh 내구 레이스 하이퍼카"),
        ps: Some(690.0),
        a: 1.66,
        b: 1.49,
        tf: 1.66,
        tr: 1.62,
        rw: 0.35,
        hcg: 0.36,
        hr: 0.05,
        gears: gr(7, 105.0, 356.0, 8200.0),
        red: 8200.0,
        up: 7950.0,
        drv: Some("후륜"),
        hl: 2.5,
        hw: 1.0,
        shape: Shape::Turbo,
        snd: Some("v8r"),
        kf: 150e3,
        kr: 150e3,
        arf: 100e3,
        arr: 95e3,
        spec: patch!(mx: 0.97, ice: 507.0, mass: 1120.0, grip: 1.02, eff: 0.95, gk: 0.97, cla: 4.0, cda: 0.83, aero_bal: 0.455, brake: 1.0, bias: 0.57, lock: 24.0),
        real: Some([0.0, 0.0, 345.0]),
        ..blank(V::Hyper)
    });
    let volt = road(VehicleDef {
        eng: Some(-1.0),
        vlim: Some(302.0),
        name: "한울. EV 650",
        tag: "한국 고성능 전기차",
        desc: Some("듀얼 모터 전기 크로스오버"),
        ps: Some(650.0),
        a: 1.44,
        b: 1.46,
        tf: 1.66,
        tr: 1.67,
        rw: 0.365,
        hcg: 0.5,
        hr: 0.15,
        gears: single(14.59),
        red: 21000.0,
        up: 99999.0,
        awd: true,
        drv: Some("사륜"),
        hl: 2.32,
        hw: 0.97,
        shape: Shape::Ev,
        snd: Some("ev"),
        spec: patch!(roll: 0.42, hcg: 0.26, mx: 0.88, ice: 478.0, mass: 1900.0, grip: 1.1, eff: 0.92, cla: 1.8, cda: 0.62, aero_bal: 0.42, brake: 1.12, bias: 0.6, lock: 35.0),
        real: Some([2.4, 8.2, 302.0]),
        ..blank(V::Volt)
    });
    let civic = |id: V, name: &'static str, tag: &'static str, vmax: f64, d: VehicleDef| {
        road(VehicleDef {
            name,
            tag,
            vlim: Some(vmax),
            red: 4200.0,
            up: 3900.0,
            shape: Shape::Turbo,
            snd: Some("v8"),
            drv: Some("후륜"),
            ..VehicleDef { id, ..d }
        })
    };
    let van = civic(
        V::Van,
        "해온. 승합 9",
        "도시의 승합차",
        168.0,
        VehicleDef {
            a: 1.58,
            b: 1.62,
            tf: 1.66,
            tr: 1.66,
            rw: 0.35,
            hcg: 0.72,
            hr: 0.2,
            gears: gr(6, 34.0, 190.0, 4200.0),
            hl: 2.62,
            hw: 0.98,
            seat: [-0.42, 0.42, -0.62],
            spec: patch!(roll: 0.4, hcg: 0.4, mx: 0.9, ice: 150.0, mass: 2150.0, grip: 0.9, cla: 0.6, cda: 0.95, aero_bal: 0.42, bias: 0.6, lock: 37.0, gmax: 1.0),
            real: Some([11.0, 44.0, 168.0]),
            ..blank(V::Van)
        },
    );
    let bus = civic(
        V::Bus,
        "해온. 시내버스",
        "도시의 시내버스",
        112.0,
        VehicleDef {
            a: 2.75,
            b: 2.55,
            tf: 2.04,
            tr: 1.9,
            rw: 0.47,
            hcg: 1.0,
            hr: 0.28,
            gears: gr(6, 24.0, 128.0, 4200.0),
            hl: 5.45,
            hw: 1.25,
            seat: [-0.78, 0.62, -4.2],
            door: 2.2,
            floor: [-3.4, 3.4],
            spec: patch!(roll: 0.3, hcg: 0.42, mx: 0.9, ice: 270.0, mass: 9800.0, grip: 0.8, cla: 0.4, cda: 2.6, aero_bal: 0.42, bias: 0.56, lock: 46.0, gmax: 0.9),
            real: Some([19.0, 80.0, 112.0]),
            ..blank(V::Bus)
        },
    );
    let truck = civic(
        V::Truck,
        "해온. 냉동탑차 5",
        "도시의 화물차",
        132.0,
        VehicleDef {
            a: 2.05,
            b: 1.85,
            tf: 1.86,
            tr: 1.74,
            rw: 0.42,
            hcg: 0.98,
            hr: 0.28,
            gears: gr(6, 27.0, 150.0, 4200.0),
            hl: 3.6,
            hw: 1.12,
            seat: [-0.5, 0.72, -1.75],
            door: 1.7,
            spec: patch!(roll: 0.32, hcg: 0.44, mx: 0.9, ice: 190.0, mass: 5200.0, grip: 0.82, cla: 0.4, cda: 1.9, aero_bal: 0.42, bias: 0.58, lock: 42.0, gmax: 0.92),
            real: Some([17.0, 70.0, 132.0]),
            ..blank(V::Truck)
        },
    );
    [
        f1, gt, suv, tow, hk731, sky, sedan, hook, rally, dune, monster, silver, alpen, verm, nero,
        stella, hyper, volt, van, bus, truck,
    ]
}

// ---------------------------------------------------------------- 자율주행

/// 자율주행 단계별 성능 (`FSD[L]`, L >= 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FsdBoost {
    /// 추진 가속 (m/s²).
    pub a: f64,
    /// 최고속 (km/h).
    pub v: f64,
    pub g: f64,
    pub gm: f64,
    pub df: f64,
    pub cla: f64,
    pub b: f64,
    /// 노면 자세 보정 한계 (`as`).
    pub as_: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FsdLevel {
    /// 한계 사용률.
    pub use_: f64,
    /// 0단계(순정)는 없다.
    pub boost: Option<FsdBoost>,
}

macro_rules! fsd {
    ($u:expr, $a:expr, $v:expr, $g:expr, $gm:expr, $df:expr, $cla:expr, $b:expr, $as_:expr) => {
        FsdLevel {
            use_: $u,
            boost: Some(FsdBoost {
                a: $a,
                v: $v,
                g: $g,
                gm: $gm,
                df: $df,
                cla: $cla,
                b: $b,
                as_: $as_,
            }),
        }
    };
}

pub static FSD: [FsdLevel; 6] = [
    FsdLevel {
        use_: 0.74,
        boost: None,
    },
    fsd!(0.6, 60.0, 680.0, 4.2, 1.7, 13.0, 9.0, 66.0, 420.0),
    fsd!(0.78, 40.0, 560.0, 2.9, 1.5, 9.0, 7.0, 48.0, 170.0),
    fsd!(0.83, 27.0, 470.0, 2.25, 1.42, 6.5, 5.0, 34.0, 80.0),
    fsd!(0.86, 15.0, 385.0, 1.65, 1.32, 3.8, 3.2, 19.0, 26.0),
    fsd!(0.88, 8.0, 310.0, 1.28, 1.25, 2.2, 2.1, 10.0, 14.0),
];

const FUB: [f64; 6] = [0.0, 1.0, 0.9, 0.83, 0.79, 0.74];

/// 차종마다 원래 성능보다 낮아지지 않게 하면서 단계 성능을 얹는다
/// (`fsdSpec(L, base, d, dirt)`).
pub fn fsd_spec(level: usize, base: &Spec, d: &VehicleDef, dirt: f64) -> SpecPatch {
    let Some(f) = FSD.get(level).and_then(|f| f.boost) else {
        return SpecPatch::EMPTY;
    };
    let b = base;
    let up = |k: Option<f64>, v: f64| m::max(m::or(k.unwrap_or(f64::NAN), 0.0), v);
    let kn = 189.0 * b.mass;
    let off = b.off.is_some_and(m::truthy);
    let sp = |kf: f64| m::clamp(kn / kf, 1.0, if m::truthy(dirt) || off { 1.8 } else { 5.0 });
    let g = up(Some(b.grip), f.g);
    let sedan = d.id == VehicleId::Sedan;
    let mut out = patch!(
        grip: g,
        gmax: up(b.gmax, f.gm),
        df_max: if b.cla > f.cla && !b.df_max.is_some_and(m::truthy) && level > 1 {
            0.0
        } else {
            up(b.df_max, f.df)
        },
        cla: up(Some(b.cla), f.cla),
        hcg: m::min(
            m::or(b.hcg.unwrap_or(f64::NAN), d.hcg),
            0.16 + m::max(0.0, d.rw - 0.36) * 0.9,
        ),
        roll: m::min(m::or(b.roll.unwrap_or(f64::NAN), 1.0), 0.16),
        off_g: up(b.off_g, 0.2),
        spring_f: sp(d.kf),
        spring_r: sp(d.kr),
        arb_f: if sedan { 3.0 } else { 1.6 },
        arb_r: if sedan { 3.0 } else { 1.6 },
        brake: b.brake * g / b.grip,
        mx: 1.0,
        gk: m::min(m::or(b.gk.unwrap_or(f64::NAN), 1.0), 0.8),
        pa: f.a,
        pa_k: 0.8,
        pb: f.b,
        vmx: f.v / 3.6,
    );
    if b.sim_k.is_some_and(m::truthy) {
        out.sim_k = Some(0.7);
        out.sim_l = Some(1.6);
        out.sim_df = Some(0.0);
    }
    out
}

/// `fsdUse(L, b)`
pub fn fsd_use(level: usize, b: &Spec) -> f64 {
    if b.grip > FSD[level].boost.map_or(f64::NAN, |f| f.g) {
        m::min(FSD[level].use_, FUB[level])
    } else {
        FSD[level].use_
    }
}

// ---------------------------------------------------------------- ui.js

/// 선택할 수 있는 차량 (`CARS`).
pub const CARS: [VehicleId; 17] = [
    VehicleId::F1,
    VehicleId::Sky,
    VehicleId::Hk731,
    VehicleId::Sedan,
    VehicleId::Hook,
    VehicleId::Rally,
    VehicleId::Dune,
    VehicleId::Monster,
    VehicleId::Hyper,
    VehicleId::Verm,
    VehicleId::Nero,
    VehicleId::Stella,
    VehicleId::Silver,
    VehicleId::Alpen,
    VehicleId::Volt,
    VehicleId::Gt,
    VehicleId::Suv,
];

/// `{ ...SPEC, ...VEH[t].spec }`
pub fn base_spec(t: VehicleId) -> Spec {
    let mut s = SPEC;
    s.apply(&t.def().spec);
    s
}

/// 성능 조절 배율을 적용한 patch (`buildSpec`). `mods`는 (원본 속성 이름, 배율).
pub fn build_spec<'a>(t: VehicleId, mods: impl IntoIterator<Item = (&'a str, f64)>) -> SpecPatch {
    let b = base_spec(t);
    let mut o = SpecPatch::EMPTY;
    for (k, mult) in mods {
        o.set(k, b.get(k).unwrap_or(f64::NAN) * mult);
    }
    if let Some(diff) = o.diff {
        o.diff = Some(m::min(0.95, diff));
    }
    o
}

/// 슬라이더 값 표시 방식. `v`는 `base * m`, `m`은 배율.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderUnit {
    /// `round(v * 1.35962)` 마력.
    Horsepower,
    /// `v.toFixed(1)` MJ.
    Megajoule,
    /// `round(v)` kg.
    Kilogram,
    /// `round(m * 100)` %.
    PercentOfBase,
    /// `(v * 100).toFixed(1)` %.
    Share,
    /// `round(min(.95, v) * 100)` %.
    DiffLock,
    /// `m.toFixed(2)`.
    Ratio,
    /// `round(v)`°.
    Degree,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slider {
    pub group: &'static str,
    /// 원본 spec 속성 이름.
    pub key: &'static str,
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    pub unit: SliderUnit,
    /// 이 차종에만 보인다.
    pub only: Option<VehicleId>,
}

macro_rules! sl {
    ($g:expr, $k:expr, $l:expr, $a:expr, $z:expr, $u:ident) => {
        sl!($g, $k, $l, $a, $z, $u, None)
    };
    ($g:expr, $k:expr, $l:expr, $a:expr, $z:expr, $u:ident, $only:expr) => {
        Slider {
            group: $g,
            key: $k,
            label: $l,
            min: $a,
            max: $z,
            unit: SliderUnit::$u,
            only: $only,
        }
    };
}

/// `SL` (순서 유지). 단계는 0.01이다.
pub static SLIDERS: [Slider; 18] = [
    sl!("출력", "ice", "엔진 출력", 0.5, 2.5, Horsepower),
    sl!(
        "출력",
        "mgu",
        "전기 모터 출력",
        0.0,
        2.5,
        Horsepower,
        Some(VehicleId::F1)
    ),
    sl!(
        "출력",
        "battery",
        "배터리 용량",
        0.5,
        3.0,
        Megajoule,
        Some(VehicleId::F1)
    ),
    sl!("차체", "mass", "무게", 0.6, 1.5, Kilogram),
    sl!("차체", "grip", "타이어 그립", 0.6, 1.6, PercentOfBase),
    sl!("차체", "cla", "다운포스", 0.2, 2.5, PercentOfBase),
    sl!("차체", "cda", "공기저항", 0.5, 1.6, PercentOfBase),
    sl!("차체", "brake", "제동력", 0.5, 2.0, PercentOfBase),
    sl!("세팅", "aeroBal", "다운포스 앞 비율", 0.85, 1.15, Share),
    sl!("세팅", "bias", "브레이크 앞 비율", 0.85, 1.15, Share),
    sl!(
        "세팅",
        "springF",
        "앞 서스펜션 강도",
        0.5,
        1.8,
        PercentOfBase
    ),
    sl!(
        "세팅",
        "springR",
        "뒤 서스펜션 강도",
        0.5,
        1.8,
        PercentOfBase
    ),
    sl!("세팅", "arbF", "앞 안티롤바", 0.3, 2.0, PercentOfBase),
    sl!("세팅", "arbR", "뒤 안티롤바", 0.3, 2.0, PercentOfBase),
    sl!("세팅", "ride", "지상고", 0.6, 2.0, PercentOfBase),
    sl!("세팅", "diff", "디퍼렌셜 잠금", 0.0, 2.0, DiffLock),
    sl!(
        "세팅",
        "final",
        "기어비 (낮음: 가속, 높음: 최고속)",
        0.75,
        1.3,
        Ratio
    ),
    sl!("세팅", "lock", "최대 조향각", 0.6, 1.8, Degree),
];

/// 성능 조절 프리셋 (`PRE`). F1이 아니면 `mgu`, `battery`는 지운다.
pub fn preset(name: &str, car: VehicleId) -> Option<Vec<(&'static str, f64)>> {
    let mut p: Vec<(&'static str, f64)> = match name {
        "기본" => vec![],
        "직선형" => vec![("cda", 0.78), ("cla", 0.7), ("final", 1.06)],
        "코너형" => vec![("cla", 1.35), ("cda", 1.18), ("final", 0.95)],
        "한계 돌파" => vec![
            ("ice", 1.8),
            ("mgu", 1.8),
            ("grip", 1.3),
            ("cla", 1.5),
            ("brake", 1.4),
            ("mass", 0.85),
            ("final", 1.2),
            ("battery", 2.0),
        ],
        _ => return None,
    };
    if car != VehicleId::F1 {
        p.retain(|(k, _)| *k != "mgu" && *k != "battery");
    }
    Some(p)
}

pub const PRESET_NAMES: [&str; 4] = ["기본", "직선형", "코너형", "한계 돌파"];

/// 주행 보조 설정.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Assist {
    pub tc: bool,
    pub abs: bool,
    pub steer: bool,
    pub brake: bool,
    pub gear: bool,
    pub line: bool,
}

impl Assist {
    pub const BEGINNER: Assist = Assist {
        tc: true,
        abs: true,
        steer: true,
        brake: true,
        gear: true,
        line: true,
    };
    pub const NORMAL: Assist = Assist {
        brake: false,
        ..Assist::BEGINNER
    };
    pub const PRO: Assist = Assist {
        tc: false,
        abs: false,
        steer: false,
        brake: false,
        gear: false,
        line: false,
    };
}

impl Default for Assist {
    fn default() -> Self {
        Assist::NORMAL
    }
}

/// `ASS`
pub const ASSIST_PRESETS: [(&str, Assist); 3] = [
    ("입문", Assist::BEGINNER),
    ("일반", Assist::NORMAL),
    ("프로", Assist::PRO),
];

/// `DEF` 중 게임 진행에 쓰는 값.
#[derive(Debug, Clone, PartialEq)]
pub struct DefaultSetup {
    pub track: &'static str,
    pub car: VehicleId,
    pub tyre: TyreId,
    pub mode: &'static str,
    pub auto_tow: bool,
    pub steer: &'static str,
    pub msens: f64,
    pub god: bool,
    pub pit_tyre: &'static str,
    pub grip: &'static str,
    pub drift_angle: f64,
    pub drift_boost: bool,
    pub n_ai: u32,
    pub skill: f64,
    pub laps: u32,
    pub grid: u32,
    pub klass: &'static str,
    pub same: bool,
    pub assist: Assist,
    pub sens: f64,
    pub p2_car: VehicleId,
    pub p2_tyre: TyreId,
}

pub const DEFAULT_SETUP: DefaultSetup = DefaultSetup {
    track: "spa",
    car: VehicleId::F1,
    tyre: TyreId::Soft,
    mode: "race",
    auto_tow: false,
    steer: "key",
    msens: 1.0,
    god: false,
    pit_tyre: "same",
    grip: "high",
    drift_angle: 38.0,
    drift_boost: true,
    n_ai: 19,
    skill: 0.97,
    laps: 3,
    grid: 12,
    klass: "same",
    same: false,
    assist: Assist::NORMAL,
    sens: 0.0,
    p2_car: VehicleId::F1,
    p2_tyre: TyreId::Soft,
};

/// 타이어의 온도, 마모, 접지력 상수. 원본 `Car.step`에 박혀 있던 값이다.
/// 차마다 [`crate::physics::Car::tyre_model`]에 둔다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TyreModel {
    /// 새 타이어의 표면, 속 온도.
    pub start_temp: f64,
    /// 트랙에 놓을 때 보장하는 최저 온도.
    pub place_temp: f64,
    /// 적정 온도보다 낮을 때와 높을 때의 온도 폭.
    pub window_cold: f64,
    pub window_hot: f64,
    /// 폭만큼 벗어났을 때 잃는 접지력 비율과 (폭 단위 제곱) 상한.
    pub temp_grip_loss: f64,
    pub temp_loss_cap: f64,
    /// 접지력 단계의 `hold`가 온도 손실을 줄이는 정도.
    pub hold_factor: f64,
    /// 마모에 따른 접지력 손실: 제곱 항과 1차 항.
    pub wear_quad: f64,
    pub wear_lin: f64,
    /// 미끄럼 일에 따른 가열.
    pub heat_rate: f64,
    pub heat_front: f64,
    pub heat_rear: f64,
    /// 추진기가 있는 차의 가열 비율.
    pub push_heat: f64,
    /// 식는 쪽: 바깥 온도, 기본 냉각, 속도 냉각.
    pub ambient: f64,
    pub cooling: f64,
    pub cooling_speed: f64,
    /// 표면에서 속으로 가는 열.
    pub core_exchange: f64,
    /// 하중 * 속도에 따른 가열.
    pub load_heat: f64,
    pub core_rate: f64,
    pub wear_rate: f64,
    pub max_temp: f64,
    /// 온도·마모 모델 ([`TyreModel::sim`]). `None`이면 위의 원본 식.
    pub sim: Option<crate::tyre::SimTyres>,
}

impl TyreModel {
    /// 원본 JS와 같은 값.
    pub const fn original() -> TyreModel {
        TyreModel {
            start_temp: 80.0,
            place_temp: 78.0,
            window_cold: 62.0,
            window_hot: 48.0,
            temp_grip_loss: 0.16,
            temp_loss_cap: 1.6,
            hold_factor: 0.6,
            wear_quad: 0.22,
            wear_lin: 0.05,
            heat_rate: 3.6e-4,
            heat_front: 1.12,
            heat_rear: 0.92,
            push_heat: 0.3,
            ambient: 32.0,
            cooling: 0.035,
            cooling_speed: 0.0016,
            core_exchange: 0.22,
            load_heat: 1.35e-5,
            core_rate: 0.035,
            wear_rate: 2.1e-9,
            max_temp: 180.0,
            sim: None,
        }
    }
}

impl Default for TyreModel {
    fn default() -> Self {
        TyreModel::original()
    }
}
