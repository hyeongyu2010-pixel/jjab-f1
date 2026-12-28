//! 온라인 경기에서 전송 방식과 무관한 부분 (`networld.js`, `net.js`의 `packCars`):
//! 차 상태 압축, 주고받는 값, 예측, 맡은 사람 규칙. 소켓은 없다.
//! 월드에 적용하는 코드는 [`crate::world`]의 `net_*` 메서드다.
//!
//! 원본은 모두가 모두에게 직접 보내는 망(mesh)이고, 차마다 맡은 사람이 자기 차의
//! 상태를 낸다. 방장을 가운데 둔 별(star) 망에서는 다음이 달라진다.
//! - 방장은 다른 사람의 [`Snapshot`]을 그대로 전달해야 한다. 받는 쪽에는 처음
//!   보낸 사람의 번호를 넘긴다 (방장 번호로 바꾸면 [`claim_rule`]이 틀어진다).
//! - 같은 차를 동시에 가지려 하면 원본처럼 번호가 작은 쪽이 이긴다. 방장이 모든
//!   소식을 거치므로 방장이 판정해도 결과는 같다.
//! - AI를 돌리는 사람([`NetFrame::host`])은 망의 방장과 같다. 원본은 경기에 남아
//!   있는 첫 사람이 이어받지만, 별 망은 방장이 나가면 경기가 끝난다.

// `!(l > 0.5)`는 NaN도 버린다.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use std::collections::HashMap;

use crate::jsmath::{clamp, cos, hypot, max, round, sin};
use crate::ped::Ped;
use crate::vehicles::{SpecPatch, TyreId, VehicleId};
use crate::world::{Entry, GameMode, HailState, Klass, Pilot};

/// 차 한 대의 압축 크기.
pub const CAR_BYTES: usize = 65;
/// 최대 인원 (`MAX`).
pub const MAX_PEERS: u8 = 8;
/// 한 번에 보내는 차 수.
pub const MAX_CARS: usize = 18;

/// 차 한 대의 상태 (`packCars`의 한 칸).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarState {
    pub id: u8,
    /// 맡은 횟수 (8비트로 돈다).
    pub cl: u8,
    pub p: [f64; 3],
    pub q: [f64; 4],
    pub v: [f64; 3],
    pub w: [f64; 3],
    pub steer: f64,
    pub thr: f64,
    pub brk: f64,
    pub gear: i32,
    pub fl: u8,
    pub fl2: u8,
    pub rpm: f64,
    pub slip: f64,
    pub lost: u8,
    pub surf: u8,
    pub dm: [f64; 5],
    pub raw: i32,
    pub i: i32,
    pub soc: f64,
    pub ty: TyreId,
    pub fix: u8,
    pub laps: u8,
    /// 완주 시각 (s). 0이면 아직.
    pub fin: f64,
    pub bed: f64,
    /// 최고 랩 (s). 0이면 없음.
    pub bl: f64,
}

/// 원본의 `Math.round`와 범위 제한. `NaN`은 0이 된다.
fn lim(v: f64, lo: f64, hi: f64) -> f64 {
    let r = round(v);
    if r.is_nan() {
        0.0
    } else {
        r.clamp(lo, hi)
    }
}

/// 빅엔디언으로 압축한다. 원본의 base64를 푼 바이트와 같다.
pub fn pack_cars(list: &[CarState]) -> Vec<u8> {
    let mut b = Vec::with_capacity(CAR_BYTES * list.len());
    for s in list {
        let u8_ = |b: &mut Vec<u8>, v: f64| b.push(lim(v, 0.0, 255.0) as u8);
        let i8_ = |b: &mut Vec<u8>, v: f64| b.push(lim(v, -127.0, 127.0) as i8 as u8);
        let i16_ = |b: &mut Vec<u8>, v: f64| {
            b.extend_from_slice(&(lim(v, -32767.0, 32767.0) as i16).to_be_bytes())
        };
        let u32_ = |b: &mut Vec<u8>, v: f64| {
            b.extend_from_slice(&(lim(v, 0.0, 4294967295.0) as u32).to_be_bytes())
        };
        b.push(s.id);
        b.push(s.cl);
        for v in s.p {
            b.extend_from_slice(&(v as f32).to_be_bytes());
        }
        for v in s.q {
            i16_(&mut b, v * 32000.0);
        }
        for v in s.v {
            i16_(&mut b, v * 80.0);
        }
        for v in s.w {
            i16_(&mut b, v * 500.0);
        }
        i8_(&mut b, s.steer * 127.0);
        u8_(&mut b, s.thr * 255.0);
        u8_(&mut b, s.brk * 255.0);
        i8_(&mut b, f64::from(s.gear));
        b.push(s.fl);
        b.push(s.fl2);
        u8_(&mut b, s.rpm / 70.0);
        u8_(&mut b, s.slip * 60.0);
        b.push((s.lost & 15) | (s.surf << 4));
        for v in s.dm {
            u8_(&mut b, v * 255.0);
        }
        i16_(&mut b, f64::from(s.raw));
        i16_(&mut b, f64::from(s.i));
        u8_(&mut b, s.soc * 255.0);
        b.push(match s.ty {
            TyreId::Soft => 1,
            TyreId::Medium => 2,
            TyreId::Hard => 3,
        });
        b.push(s.fix);
        b.push(s.laps);
        u32_(&mut b, s.fin * 1000.0);
        u8_(&mut b, s.bed * 255.0);
        u32_(&mut b, s.bl * 1000.0);
    }
    b
}

/// 받은 바이트를 푼다. 값이 이상한 차는 버린다.
pub fn unpack_cars(b: &[u8]) -> Vec<CarState> {
    // 원본은 base64 4000자까지만 받는다
    if b.len().div_ceil(3) * 4 > 4000 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for rec in b.as_chunks::<CAR_BYTES>().0 {
        let mut o = 0;
        let mut take = |n: usize| {
            let s = &rec[o..o + n];
            o += n;
            s.iter().fold(0u32, |a, &x| (a << 8) | u32::from(x))
        };
        let id = take(1) as u8;
        let cl = take(1) as u8;
        let p = [0; 3].map(|_| f64::from(f32::from_bits(take(4))));
        let h = |v: u32| f64::from(v as u16 as i16);
        let mut q = [0; 4].map(|_| h(take(2)) / 32000.0);
        let v = [0; 3].map(|_| h(take(2)) / 80.0);
        let w = [0; 3].map(|_| h(take(2)) / 500.0);
        let steer = f64::from(take(1) as u8 as i8) / 127.0;
        let thr = f64::from(take(1)) / 255.0;
        let brk = f64::from(take(1)) / 255.0;
        let gear = i32::from(take(1) as u8 as i8);
        let fl = take(1) as u8;
        let fl2 = take(1) as u8;
        let rpm = f64::from(take(1)) * 70.0;
        let slip = f64::from(take(1)) / 60.0;
        let z = take(1) as u8;
        let dm = [0; 5].map(|_| f64::from(take(1)) / 255.0);
        let raw = i32::from(take(2) as u16 as i16);
        let i = i32::from(take(2) as u16 as i16);
        let soc = f64::from(take(1)) / 255.0;
        let ty = match take(1) {
            2 => TyreId::Medium,
            3 => TyreId::Hard,
            _ => TyreId::Soft,
        };
        let fix = take(1) as u8;
        let laps = take(1) as u8;
        let fin = f64::from(take(4)) / 1000.0;
        let bed = f64::from(take(1)) / 255.0;
        let bl = f64::from(take(4)) / 1000.0;
        let l = hypot(hypot(q[0], q[1]), hypot(q[2], q[3]));
        if !p.iter().all(|v| v.is_finite() && v.abs() < 2e4) || !(l > 0.5) {
            continue;
        }
        q = q.map(|v| v / l);
        out.push(CarState {
            id,
            cl,
            p,
            q,
            v,
            w,
            steer,
            thr,
            brk,
            gear,
            fl,
            fl2,
            rpm,
            slip,
            lost: z & 15,
            surf: (z >> 4).min(4),
            dm,
            raw,
            i,
            soc,
            ty,
            fix,
            laps,
            fin,
            bed,
            bl,
        });
    }
    out
}

/// 찌그러짐 하나: `[차, 번호, 종류, x, y, z, dx, dz, s, vt, sd]`.
pub type DentRec = [f64; 11];

/// 걷는 사람: 상태, 위치 3, yaw, 속도 3, crouch, helmet, sit, rx, air, land,
/// emote, ledge.t.
pub type PedRec = [f64; 16];

/// 내가 건 견인줄.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RopeRec {
    /// 건 차의 번호.
    pub v: u8,
    /// 걸린 차의 번호.
    pub c: u8,
    pub len: f64,
    pub va: u8,
    pub cb: u8,
}

/// 한 사람이 보내는 상태 (`snap()`).
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// 경기 번호.
    pub race: u32,
    /// 공유 시계 (ms).
    pub t: f64,
    /// [`pack_cars`].
    pub cars: Vec<u8>,
    pub dents: Vec<DentRec>,
    pub ped: Option<PedRec>,
    pub rope: Option<RopeRec>,
}

/// 경기 참가자 (`R.pl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetPlayer {
    pub peer: u32,
    pub slot: u8,
    /// 출발 자리. 0이면 늦게 들어온 사람.
    pub grid: u32,
}

/// 대기실 설정 (`R.cfg`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NetConfig {
    pub mode: GameMode,
    pub ai: u32,
    /// AI 차 등급. `None`은 "각자 고른 차 섞기".
    pub klass: Option<Klass>,
    /// 방장의 차.
    pub hc: VehicleId,
    pub skill: f64,
    /// 성능 조절 허용.
    pub tun: bool,
    /// 타이어 온도·마모 모델. 모두 같아야 한다.
    pub tyre_sim: bool,
    /// 웜업 바퀴. 방장은 [`crate::world::World::net_warmup_done`]이 참이 되거나
    /// 건너뛴 뒤에 [`NetRace::go`]를 정한다.
    pub warmup: bool,
    /// 방장이 고른 날씨. 모두 [`NetRace::sd`]를 씨앗으로 만든다.
    pub weather: crate::weather::WeatherKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NetRace {
    pub id: u32,
    pub players: Vec<NetPlayer>,
    /// 0..1 난수. 출발 시점과 AI 선수를 정한다.
    pub sd: f64,
    /// 출발등이 켜지는 시각 (공유 시계, ms).
    pub go: Option<f64>,
    pub cfg: NetConfig,
}

/// 참가자의 프로필.
#[derive(Debug, Clone, PartialEq)]
pub struct NetProfile {
    pub pilot: Pilot,
    pub car: VehicleId,
    /// 그 사람의 성능 조절값 (`specOf`).
    pub spec: SpecPatch,
    pub tyre: TyreId,
    pub cheat: bool,
    /// F1 도색.
    pub col: Option<[String; 3]>,
}

/// 온라인 경기를 만들 때 필요한 것.
#[derive(Debug, Clone)]
pub struct NetSetup {
    /// 내 번호.
    pub me: u32,
    pub host: u32,
    pub race: NetRace,
    /// 지금 시각 (공유 시계, ms).
    pub now: f64,
    pub profiles: HashMap<u32, NetProfile>,
    /// 연결된 사람.
    pub connected: Vec<u32>,
    /// 이 경기에 들어와 있는 사람.
    pub present: Vec<u32>,
}

/// 화면 프레임마다 넣는 것.
#[derive(Debug, Clone)]
pub struct NetFrame {
    pub now: f64,
    pub host: u32,
    /// 바뀐 경기 정보.
    pub race: Option<NetRace>,
    /// 새로 알게 된 프로필.
    pub profiles: Vec<(u32, NetProfile)>,
    pub connected: Vec<u32>,
    /// 이 경기에 있는 사람. 빠지면 나간 것으로 친다.
    pub present: Vec<u32>,
    /// 사람마다 마지막으로 받은 상태 `(보낸 사람, 상태)`.
    pub packets: Vec<(u32, Snapshot)>,
}

/// 마지막으로 받은 자세 (`ns`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NetPose {
    pub p: [f64; 3],
    pub q: [f64; 4],
    pub v: [f64; 3],
    pub w: [f64; 3],
    /// 보낸 시각 (s).
    pub t: f64,
    /// 속력 변화율.
    pub al: f64,
    pub sp: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Predicted {
    pub p: [f64; 3],
    pub q: [f64; 4],
    pub v: [f64; 3],
}

/// 마지막 상태에서 지난 시간만큼 앞으로. 회전 속도로 굽은 길도 따라간다.
pub fn predict(s: &NetPose, now: f64) -> Predicted {
    let a = clamp(now - s.t, 0.0, 0.6);
    let (q, w) = (s.q, s.w);
    let vel = if s.sp > 1.0 {
        1.0 + s.al * a * 0.5 / s.sp
    } else {
        1.0
    };
    let an = w[1] * a;
    let k = max(0.0, vel);
    let sa = sin(an / 2.0);
    let ca = cos(an / 2.0);
    let vx = s.v[0] * ca + s.v[2] * sa;
    let vz = -s.v[0] * sa + s.v[2] * ca;
    let p = [
        s.p[0] + vx * a * k,
        s.p[1] + s.v[1] * a * k,
        s.p[2] + vz * a * k,
    ];
    let wl = hypot(hypot(w[0], w[1]), w[2]);
    let hh = wl * a / 2.0;
    let sn = if wl > 1e-4 { sin(hh) / wl } else { 0.0 };
    let (x, y, z) = (w[0] * sn, w[1] * sn, w[2] * sn);
    let cw = cos(hh);
    let s2 = sin(an);
    let c2 = cos(an);
    let k2 = if s.sp > 1.0 {
        max(0.0, 1.0 + s.al * a / s.sp)
    } else {
        1.0
    };
    Predicted {
        p,
        q: [
            q[3] * x + q[0] * cw + q[1] * z - q[2] * y,
            q[3] * y - q[0] * z + q[1] * cw + q[2] * x,
            q[3] * z + q[0] * y - q[1] * x + q[2] * cw,
            q[3] * cw - q[0] * x - q[1] * y - q[2] * z,
        ],
        v: [
            (s.v[0] * c2 + s.v[2] * s2) * k2,
            s.v[1],
            (-s.v[0] * s2 + s.v[2] * c2) * k2,
        ],
    }
}

/// 남이 보낸 차 상태를 받아들일지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    Ignore,
    /// 맡은 사람의 소식.
    Update,
    /// 동시에 가지려다 번호가 작은 사람이 이겼다.
    Win,
    /// 더 나중에 가져갔다. 차를 빼앗긴 것이다.
    Newer,
}

/// `cl`, `own`: 내가 아는 값. `owner`: 지금 맡은 사람 (AI면 방장).
pub fn claim_rule(cl: u8, own: Option<u32>, owner: Option<u32>, peer: u32, their_cl: u8) -> Claim {
    if their_cl == cl {
        if Some(peer) == owner {
            return Claim::Update;
        }
        match own {
            Some(o) if their_cl != 0 && peer <= o => Claim::Win,
            _ => Claim::Ignore,
        }
    } else if their_cl.wrapping_sub(cl) < 128 {
        Claim::Newer
    } else {
        Claim::Ignore
    }
}

/// 차 한 대의 온라인 정보.
#[derive(Debug, Clone, Default)]
pub struct NetCar {
    /// 모두에게 같은 차 번호: 0..8 사람, 8.. AI, 40.. 세워 둔 차, 60.. 견인차,
    /// 90.. 나머지.
    pub nid: u8,
    pub cl: u8,
    /// 맡은 사람.
    pub own: Option<u32>,
    /// 맡은 사람이 없으면 방장이 돌리는 AI 차.
    pub ai: bool,
    /// 사람의 차.
    pub human: bool,
    /// 원래 주인.
    pub home_of: Option<u32>,
    pub ns: Option<NetPose>,
    pub cmd: Option<CarState>,
    /// 한 번이라도 받았는지.
    pub sn: bool,
    /// 화면 위치 오차 (천천히 줄인다).
    pub er: [f64; 3],
    pub hit_t: Option<f64>,
    pub miss: u32,
    /// 받은 `(바퀴, 트랙 인덱스)`.
    pub nr: Option<(i32, i32)>,
    pub dent_p: u32,
    pub fixed_p: u32,
    pub pit_start: bool,
    pub skill: f64,
    pub seed: f64,
}

/// 걷고 있는 다른 사람.
#[derive(Debug, Clone)]
pub struct RemotePed {
    pub peer: u32,
    pub on: bool,
    pub ped: Ped,
    pub id: Pilot,
    pub sit: f64,
    pub hc: HailState,
    pub base: [f64; 3],
    pub ty: f64,
    pub pt: f64,
    pub er: [f64; 3],
}

/// 온라인 경기 상태.
#[derive(Debug, Clone)]
pub struct NetState {
    pub me: u32,
    /// AI를 돌리는 사람.
    pub sh: u32,
    pub race: NetRace,
    pub now: f64,
    pub profiles: HashMap<u32, NetProfile>,
    pub connected: Vec<u32>,
    pub present: Vec<u32>,
    /// 차의 `id` → 온라인 정보.
    pub cars: HashMap<usize, NetCar>,
    /// 차 번호 → 차의 `id`.
    pub by_nid: HashMap<u8, usize>,
    /// 걷는 다른 사람들 (처음 본 순서).
    pub peds: Vec<RemotePed>,
    /// 완주하고 나간 차.
    pub gone: Vec<(crate::physics::Car, Entry)>,
    /// 보낼 찌그러짐과 만든 시각.
    pub dq: Vec<(DentRec, f64)>,
    /// 사람마다 마지막으로 받은 시각.
    pub wt: Vec<(u32, f64)>,
    /// 지금 틱의 공유 시계 (s).
    pub nt: f64,
    pub late: bool,
    pub slot: u8,
    pub rot: usize,
    pub swept: bool,
    /// 출발 신호를 기다리는 중.
    pub waiting: bool,
    /// 내 차를 빼앗은 사람.
    pub robbed: Option<u32>,
}

impl NetState {
    pub fn new(s: NetSetup) -> NetState {
        let late = s.race.go.is_some_and(|go| s.now - go > 5200.0);
        NetState {
            me: s.me,
            sh: s.host,
            now: s.now,
            nt: s.now / 1000.0,
            late,
            race: s.race,
            profiles: s.profiles,
            connected: s.connected,
            present: s.present,
            cars: HashMap::new(),
            by_nid: HashMap::new(),
            peds: Vec::new(),
            gone: Vec::new(),
            dq: Vec::new(),
            wt: Vec::new(),
            slot: 0,
            rot: 0,
            swept: false,
            waiting: false,
            robbed: None,
        }
    }
}
