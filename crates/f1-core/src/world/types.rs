//! 월드의 옵션과 차, 플레이어, 사람의 경기 상태.

use std::collections::HashMap;
use std::sync::Arc;

use crate::ped::{Ped, PedInput};
use crate::people;
use crate::physics::Loc;
use crate::vehicles::{Assist, SpecPatch, TyreId, VehicleId};
use crate::weather::WeatherKind;

/// 운전석에 앉는 사람 (`pilot`, `home`, `o.me`).
#[derive(Debug, Clone, PartialEq)]
pub struct Pilot {
    pub name: String,
    pub no: u32,
    pub team: usize,
    pub face: Option<people::Face>,
    /// 플레이어가 고른 헬멧 색.
    pub helmet: Option<String>,
    /// 고른 차의 도색.
    pub paint: Option<crate::paint::Paint>,
    /// 온라인에서 이 사람의 peer 번호.
    pub peer: Option<u32>,
    pub me: bool,
}

impl Pilot {
    pub fn new(name: impl Into<String>, no: u32) -> Pilot {
        Pilot {
            name: name.into(),
            no,
            team: 0,
            face: None,
            helmet: None,
            paint: None,
            peer: None,
            me: false,
        }
    }

    pub fn from_driver(d: &people::Driver) -> Pilot {
        Pilot {
            face: Some(d.face),
            team: d.team,
            ..Pilot::new(d.name, d.no)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GameMode {
    #[default]
    Race,
    Time,
    Free,
}

/// AI와 세워 둔 차의 등급 (`klass`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Klass {
    /// 내 차와 같은 차.
    #[default]
    Same,
    F1,
    Hk,
    Off,
    Super,
    All,
}

/// 피트에서 끼울 타이어 (`pitT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PitChoice {
    #[default]
    Same,
    Tyre(TyreId),
    Keep,
}

impl PitChoice {
    /// `['same','soft','medium','hard','keep']`의 다음 값.
    pub fn next(self) -> PitChoice {
        match self {
            PitChoice::Same => PitChoice::Tyre(TyreId::Soft),
            PitChoice::Tyre(TyreId::Soft) => PitChoice::Tyre(TyreId::Medium),
            PitChoice::Tyre(TyreId::Medium) => PitChoice::Tyre(TyreId::Hard),
            PitChoice::Tyre(TyreId::Hard) => PitChoice::Keep,
            PitChoice::Keep => PitChoice::Same,
        }
    }
}

/// 2P 설정 (`o.p2`).
#[derive(Debug, Clone, PartialEq)]
pub struct SecondPlayer {
    pub car: VehicleId,
    pub spec: SpecPatch,
    pub tyre: TyreId,
    pub me: Pilot,
    pub livery: Option<[String; 3]>,
}

/// `new World(T, G, o)`의 `o`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldOptions {
    pub mode: GameMode,
    pub n_ai: u32,
    pub skill: f64,
    pub laps: u32,
    /// 내 출발 자리 (1부터).
    pub grid: u32,
    pub klass: Klass,
    /// AI의 같은 차에도 내 성능 조절을 쓴다.
    pub same: bool,
    pub car: VehicleId,
    pub spec: SpecPatch,
    pub tyre: TyreId,
    pub me: Pilot,
    pub assist: Assist,
    pub auto_tow: bool,
    /// 드리프트 각도 (도). 0이면 38.
    pub drift_a: f64,
    pub dboost: bool,
    pub god: bool,
    pub pit_t: PitChoice,
    pub cheat: bool,
    pub p2: Option<SecondPlayer>,
    /// 타이어 온도·마모에 따른 접지력 변화 ([`crate::vehicles::TyreModel::sim`])와
    /// AI의 피트 전략. 끄면 원본과 같다.
    pub tyre_sim: bool,
    /// 출발 전 웜업 바퀴 (레이스, 포장 서킷).
    pub warmup_lap: bool,
    /// 오프로드 트랙의 날씨. 맑음이면 원본과 같고 다른 트랙에서는 무시한다.
    pub weather: WeatherKind,
    /// 자유 주행 도시의 차와 사람의 수.
    pub traffic: Density,
    pub crowd: Density,
    /// 자유 주행 도시의 경찰.
    pub police: bool,
    /// 가진 돈 (원)과 차고의 차.
    pub money: u64,
    pub garage: Vec<(VehicleId, Option<crate::paint::Paint>)>,
}

/// 많고 적음.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Density {
    Few,
    Normal,
    #[default]
    Many,
}

impl Density {
    pub fn from_key(key: &str) -> Density {
        match key {
            "few" => Density::Few,
            "normal" => Density::Normal,
            _ => Density::Many,
        }
    }
}

/// 도시의 차가 맡은 일. 그리는 쪽이 지붕의 등을 고른다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Badge {
    /// 경기에 나온 차.
    #[default]
    None,
    Civil,
    Taxi,
    Police,
}

impl Default for WorldOptions {
    fn default() -> Self {
        WorldOptions {
            mode: GameMode::Race,
            n_ai: 19,
            skill: 0.97,
            laps: 3,
            grid: 12,
            klass: Klass::Same,
            same: false,
            car: VehicleId::F1,
            spec: SpecPatch::EMPTY,
            tyre: TyreId::Soft,
            me: Pilot::from_driver(&people::DRIVERS[0]),
            assist: Assist::NORMAL,
            auto_tow: false,
            drift_a: 38.0,
            dboost: true,
            god: false,
            pit_t: PitChoice::Same,
            cheat: false,
            p2: None,
            tyre_sim: false,
            warmup_lap: false,
            weather: WeatherKind::Clear,
            traffic: Density::Many,
            crowd: Density::Many,
            police: true,
            money: 0,
            garage: Vec::new(),
        }
    }
}

/// 운전과 걷기 입력 (`World.input`). 앱이 프레임마다 채운다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriveInput {
    pub thr: f64,
    pub brk: f64,
    pub steer: f64,
    pub boost: bool,
    /// -1 자동, 0 닫기, 1 열기.
    pub aero: i32,
    pub drift: bool,
    /// 아날로그 조향 장치.
    pub analog: bool,
    pub sens: f64,
    /// 비행 상승/하강, 견인줄 풀기.
    pub up: bool,
    pub dn: bool,
    // 걷기
    pub x: f64,
    pub z: f64,
    pub run: bool,
    pub walk: bool,
    /// 처리하면 월드가 `false`로 바꾼다.
    pub jump: bool,
    pub crouch: bool,
    /// 타기 키를 누르고 있다.
    pub hold: bool,
}

impl Default for DriveInput {
    fn default() -> Self {
        DriveInput {
            thr: 0.0,
            brk: 0.0,
            steer: 0.0,
            boost: false,
            aero: -1,
            drift: false,
            analog: false,
            sens: 0.0,
            up: false,
            dn: false,
            x: 0.0,
            z: 0.0,
            run: false,
            walk: false,
            jump: false,
            crouch: false,
            hold: false,
        }
    }
}

impl DriveInput {
    pub(crate) fn ped(&self) -> PedInput {
        PedInput {
            x: self.x,
            z: self.z,
            run: self.run,
            walk: self.walk,
            jump: self.jump,
            crouch: self.crouch,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayerMode {
    #[default]
    Drive,
    Foot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionKind {
    Enter,
    Exit,
}

/// 타고 내리는 동작 (`tr`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transition {
    pub kind: TransitionKind,
    pub t: f64,
    pub d: f64,
    /// 차의 `id`.
    pub car: usize,
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub yaw: f64,
}

/// 차를 세우려고 손을 든 사람이 기억하는 것.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HailState {
    /// 멈춰 주는 중인 차의 `id`.
    pub car: Option<usize>,
    pub t: f64,
    /// 서는 쪽.
    pub side: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NpcState {
    pub t: f64,
}

/// 걷는 사람: 이동 물리([`Ped`])와 월드가 더하는 값.
#[derive(Debug, Clone)]
pub struct Person {
    pub ped: Ped,
    pub id: Pilot,
    /// 앉은 정도 0..1 (타고 내리는 동작).
    pub sit: f64,
    /// 손을 든 남은 시간.
    pub hail: f64,
    pub hc: HailState,
    pub npc: Option<NpcState>,
}

impl Person {
    pub(crate) fn new(id: Pilot) -> Person {
        Person {
            ped: Ped::new(),
            id,
            sit: 0.0,
            hail: 0.0,
            hc: HailState::default(),
            npc: None,
        }
    }

    pub(crate) fn go(&self) -> &Loc {
        &self.ped.go
    }
}

/// 플레이어 한 명의 상태. 원본이 `swap()`으로 맞바꾸던 값이다.
#[derive(Debug, Clone)]
pub struct Player {
    /// 타고 있는 차의 `id` (`car`). 걷는 중이면 없다.
    pub car: Option<usize>,
    /// 내 경기 차의 `id` (`me`).
    pub me: usize,
    pub mode: PlayerMode,
    pub tr: Option<Transition>,
    pub input: DriveInput,
    /// 조향 입력의 부드럽게 한 값 (`us`).
    pub us: f64,
    pub rev_t: f64,
    /// 브레이크 보조와 착륙에 쓰는 속도 프로파일.
    pub prof: Arc<[f32]>,
    pub ped: Option<Person>,
    pub pit_t: PitChoice,
    /// 지금 고리를 걸 수 있는 차의 `id` (`aimC`).
    pub aim: Option<usize>,
}

impl Player {
    pub(crate) fn new(me: usize, pit_t: PitChoice) -> Player {
        Player {
            car: Some(me),
            me,
            mode: PlayerMode::Drive,
            tr: None,
            input: DriveInput::default(),
            us: 0.0,
            rev_t: 0.0,
            prof: Arc::from(Vec::new()),
            ped: None,
            pit_t,
            aim: None,
        }
    }
}

/// 드리프트 점수와 부스터 충전 (`car.ds`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DriftScore {
    /// 점수.
    pub p: f64,
    pub t: f64,
    /// 끊겨도 봐주는 남은 시간.
    pub g: f64,
    /// 지금 각도 (도).
    pub a: f64,
    /// 부스터 충전 시간.
    pub c: f64,
    /// 부스터 단계.
    pub l: u32,
}

/// 지도에서 찍은 목적지.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Destination {
    pub i: usize,
    pub f: f64,
    pub d: f64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// 자율주행 상태 (`car.ap`).
#[derive(Debug, Clone)]
pub struct Autopilot {
    pub level: usize,
    pub driver: crate::ai::Driver,
    pub ty: TyreId,
    /// 감속한 뒤 넘어갈 단계 (0: 끄기).
    pub to: Option<usize>,
    /// 브레이크를 밟은 시간.
    pub b: f64,
    pub s: f64,
    pub lim: f64,
    pub np: Option<Arc<[f32]>>,
    pub dest: Option<Destination>,
    pub arr: bool,
    pub g0: Option<f64>,
    pub pi: Option<usize>,
    pub bad: f64,
    pub off: Option<f64>,
    pub ot: f64,
    pub fl: Option<f64>,
}

/// 차 한 대의 경기 상태. `World::cars`와 같은 순서다.
#[derive(Debug, Clone)]
pub struct Entry {
    pub pilot: Option<Pilot>,
    /// 지금 몰고 있는 사람 (`pilotNow`).
    pub pilot_now: Option<Pilot>,
    pub home: Option<Pilot>,
    pub laps: u32,
    pub prog: i64,
    pub lap_t: f64,
    pub times: Vec<f64>,
    pub best_lap: Option<f64>,
    pub sect: [Option<f64>; 3],
    pub best_sec: [Option<f64>; 3],
    /// 24샘플 구간을 처음 지난 시각 (`stamp`).
    pub stamp: HashMap<i64, f64>,
    /// 0이면 아직. 아니면 결승선 통과 순서.
    pub finished: u32,
    pub fin_t: Option<f64>,
    pub fin_cool: bool,
    pub valid: bool,
    /// 순위 (1부터).
    pub pos: u32,
    pub racer: bool,
    pub grid: Option<u32>,
    pub livery: Option<[String; 3]>,
    /// The car's own paint, over any livery.
    pub paint: Option<crate::paint::Paint>,
    pub driver: Option<crate::ai::Driver>,
    pub last_i: usize,
    pub raw: i64,
    pub max_p: Option<i64>,
    /// 선두와의 시간차.
    pub gap: Option<f64>,
    pub cov: f64,
    pub flew: bool,
    pub sec: Option<usize>,
    pub sec_t: f64,
    pub started: bool,
    pub lap_mark: Option<i64>,
    pub out: bool,
    /// 리타이어 절차가 진행된 시간.
    pub ret: f64,
    pub park_roll: bool,
    pub ap: Option<Autopilot>,
    pub halt: u32,
    pub halt_d: Option<f64>,
    /// 출발 반응 시간.
    pub go_t: f64,
    /// 자동 견인 대기 시간.
    pub wait: f64,
    /// 피트에 선 시간.
    pub pit_t: f64,
    /// 이번 정비에 필요한 시간 (0: 정비 중 아님).
    pub svc: f64,
    pub is_cheat: bool,
    pub assist_set: bool,
    pub auto_l: usize,
    pub ds: Option<DriftScore>,
    pub no_hail: Option<f64>,
    /// 타이어 안내와 AI 피트 상태.
    pub tyre: super::TyreRace,
    pub warm: super::WarmState,
    pub badge: Badge,
}

impl Entry {
    /// The colour that marks the car on maps, when it has one of its own.
    pub fn colour(&self) -> Option<String> {
        match self.paint {
            Some(p) => Some(crate::paint::hex(p.main)),
            None => self.livery.as_ref().map(|l| l[0].clone()),
        }
    }

    pub(crate) fn new(pilot: Option<Pilot>) -> Entry {
        let paint = pilot.as_ref().and_then(|p| p.paint);
        Entry {
            pilot,
            pilot_now: None,
            home: None,
            laps: 0,
            prog: 0,
            lap_t: 0.0,
            times: Vec::new(),
            best_lap: None,
            sect: [None; 3],
            best_sec: [None; 3],
            stamp: HashMap::new(),
            finished: 0,
            fin_t: None,
            fin_cool: false,
            valid: true,
            pos: 0,
            racer: false,
            grid: None,
            livery: None,
            paint,
            driver: None,
            last_i: 0,
            raw: 0,
            max_p: None,
            gap: None,
            cov: 0.0,
            flew: false,
            sec: None,
            sec_t: 0.0,
            started: false,
            lap_mark: None,
            out: false,
            ret: 0.0,
            park_roll: false,
            ap: None,
            halt: 0,
            halt_d: None,
            go_t: 0.0,
            wait: 0.0,
            pit_t: 0.0,
            svc: 0.0,
            is_cheat: false,
            assist_set: false,
            auto_l: 0,
            ds: None,
            no_hail: None,
            tyre: Default::default(),
            warm: Default::default(),
            badge: Badge::None,
        }
    }
}
