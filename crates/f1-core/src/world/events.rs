//! `World.ev`: 화면, 소리, 네트워크가 읽는 순서 있는 사건 큐.

use super::PitReason;
use crate::vehicles::{TyreId, VehicleId};

/// 사건 하나. `who`는 어느 플레이어 화면의 일인지(0: 1P, 1: 2P)이다.
///
/// 차는 [`crate::physics::Car::id`]로 가리킨다. NPC는 `World::npcs`의 인덱스다.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub who: u8,
    pub kind: EventKind,
}

/// 비행 단계 (`fly`의 `k`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlyStage {
    /// 1: 이륙.
    Takeoff,
    /// 2: 착륙 유도 시작.
    Approach,
    /// 3: 땅에 닿음.
    Touchdown,
}

/// 자율주행 알림 (`fsd`의 `k`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsdNotice {
    On,
    /// 느린 단계로 바꾸려고 먼저 감속.
    Slow,
    /// 끄려고 먼저 감속.
    End,
    Off,
    /// 고장 등으로 강제 해제.
    Bad,
    /// 목적지 출발.
    Go,
    /// 목적지 도착.
    Arrive,
}

/// 견인줄 알림 (`rope`의 `k`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RopeNotice {
    Off,
    Fire,
    Caught,
    Miss,
    Slip,
    Hit,
    /// 끌고 온 차를 피트에서 고쳤다.
    Fix,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EventKind {
    /// `msg`: 화면에 띄울 안내문.
    Msg(String),
    /// `towmsg`
    TowMsg(&'static str),
    /// `beep`: 견인차 후진 경고음.
    Beep {
        p: [f64; 3],
    },
    /// `cut`: 견인 중 화면 전환.
    Cut,
    /// `light`: 켜진 출발등 수 1..=5.
    Light {
        n: u32,
    },
    /// `go`: 출발.
    Go,
    Fly {
        stage: FlyStage,
    },
    Fsd {
        notice: FsdNotice,
        level: Option<usize>,
    },
    Rope {
        notice: RopeNotice,
        car: Option<usize>,
        /// 온라인에서 고리를 건 사람.
        by: Option<String>,
    },
    /// 내 차가 고장 남.
    Dead,
    /// 내 차가 부딪힘.
    Hit {
        v: f64,
    },
    Shift {
        d: i32,
    },
    /// `driftLv`: 부스터 충전 단계 1..=3.
    DriftLevel {
        level: u32,
    },
    /// 드리프트 점수. 0이면 부딪혀 무효.
    Drift {
        points: f64,
    },
    Nitro {
        level: usize,
    },
    Sector {
        /// 1..=3
        n: u32,
        time: f64,
        best: Option<f64>,
    },
    Lap {
        car: usize,
        time: f64,
        valid: bool,
        /// 지금까지의 랩 수.
        n: u32,
        best: Option<f64>,
        /// 이 랩에 쓴 자율주행 단계 (0: 없음).
        auto: usize,
    },
    Finish {
        pos: u32,
    },
    Pit {
        car: usize,
        /// 새로 끼운 타이어 (`keep`이면 없음).
        tyre: Option<TyreId>,
        fix: bool,
    },
    /// 제자리 수리를 했다.
    Repair {
        car: usize,
    },
    Retire {
        car: usize,
        npc: usize,
    },
    /// `tyre_sim`: 곧 피트에 들어와야 한다. 띄울지는 UI의 설정이 정한다.
    PitSoon {
        car: usize,
        reason: PitReason,
        /// 남은 거리에 맞는 타이어.
        compound: TyreId,
        text: String,
    },
    /// `tyre_sim`: 이번 랩에 들어와야 한다.
    PitNow {
        car: usize,
        reason: PitReason,
        compound: TyreId,
        text: String,
    },
    Exit,
    /// 달리는 차에서 뛰어내림.
    Bail,
    Enter {
        car: usize,
    },
    /// 2인 모드에서 2P가 다른 차로 옮겨 탐.
    Trade {
        car: usize,
        other: usize,
    },
    Steal {
        car: usize,
        npc: Option<usize>,
        /// 온라인에서 빼앗긴 사람 이름.
        victim: Option<String>,
    },
    Tow {
        truck: usize,
        car: usize,
    },
    Cheat {
        car: usize,
        spawn: bool,
    },
    /// 보행자가 차에 부딪힘.
    Bump {
        v: f64,
    },
    /// 발소리. `ped`가 없으면 착지음. `Some(0)`은 플레이어, `Some(i + 1)`은 `npcs[i]`.
    Step {
        k: u8,
        ped: Option<usize>,
    },
    Jump,
    /// 온라인: 차를 빼앗겼다.
    Robbed {
        name: String,
    },
    /// 온라인: 걷던 사람이 나갔다.
    PedGone {
        peer: u32,
    },
    /// 매장의 차를 훔쳤다.
    Theft {
        kind: VehicleId,
    },
    /// 매장의 경보음.
    Alarm {
        p: [f64; 3],
    },
    /// 유리가 깨졌다. `a`와 `b`는 마주 보는 모서리.
    Glass {
        a: [f64; 3],
        b: [f64; 3],
        v: [f64; 3],
    },
    Siren {
        p: [f64; 3],
    },
    /// 수배 단계가 올랐다.
    Wanted {
        level: u8,
    },
    /// 승강기 문이 여닫힌다.
    Lift,
    /// 은행을 털기 시작했다.
    Robbery,
    /// 훔친 돈이 내 돈이 됐다.
    Secured {
        sum: u64,
    },
    Bought {
        kind: VehicleId,
    },
    /// 차고의 차를 불렀다.
    Called {
        kind: VehicleId,
    },
    Refused {
        why: super::Refusal,
    },
    Painted,
    /// 돈이나 차고가 바뀌었다. 저장할 때다.
    Wallet,
    /// 경찰을 따돌렸다.
    Evaded,
    /// 검거됐다.
    Busted,
    /// 온라인: 차가 새로 보인다.
    View {
        car: usize,
    },
    /// 온라인: 차가 사라졌다. `car`는 `Car::id`.
    Unview {
        car: usize,
    },
}

impl EventKind {
    /// 원본 사건 이름 (`t`).
    pub fn key(&self) -> &'static str {
        use EventKind as E;
        match self {
            E::Msg(_) => "msg",
            E::TowMsg(_) => "towmsg",
            E::Beep { .. } => "beep",
            E::Cut => "cut",
            E::Light { .. } => "light",
            E::Go => "go",
            E::Fly { .. } => "fly",
            E::Fsd { .. } => "fsd",
            E::Rope { .. } => "rope",
            E::Dead => "dead",
            E::Hit { .. } => "hit",
            E::Shift { .. } => "shift",
            E::DriftLevel { .. } => "driftLv",
            E::Drift { .. } => "drift",
            E::Nitro { .. } => "nitro",
            E::Sector { .. } => "sector",
            E::Lap { .. } => "lap",
            E::Finish { .. } => "finish",
            E::Pit { .. } => "pit",
            E::Repair { .. } => "repair",
            E::Retire { .. } => "retire",
            E::PitSoon { .. } => "pitsoon",
            E::PitNow { .. } => "pitnow",
            E::Exit => "exit",
            E::Bail => "bail",
            E::Enter { .. } => "enter",
            E::Trade { .. } => "trade",
            E::Steal { .. } => "steal",
            E::Tow { .. } => "tow",
            E::Cheat { .. } => "cheat",
            E::Bump { .. } => "bump",
            E::Step { .. } => "step",
            E::Jump => "jump",
            E::Robbed { .. } => "robbed",
            E::PedGone { .. } => "pedgone",
            E::Theft { .. } => "theft",
            E::Alarm { .. } => "alarm",
            E::Glass { .. } => "glass",
            E::Siren { .. } => "siren",
            E::Wanted { .. } => "wanted",
            E::Lift => "lift",
            E::Robbery => "robbery",
            E::Secured { .. } => "secured",
            E::Bought { .. } => "bought",
            E::Called { .. } => "called",
            E::Refused { .. } => "refused",
            E::Painted => "painted",
            E::Wallet => "wallet",
            E::Evaded => "evaded",
            E::Busted => "busted",
            E::View { .. } => "view",
            E::Unview { .. } => "unview",
        }
    }
}
