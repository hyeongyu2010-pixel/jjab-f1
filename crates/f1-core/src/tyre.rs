//! 타이어 온도와 마모 모델([`TyreModel::sim`]). 원본에 없는 선택 기능이며
//! [`TyreModel::original`]에는 아무 영향이 없다. 규칙과 수치는 `docs/TYRES.md`.

use crate::physics::{Car, Wheel};
use crate::vehicles::{TyreId, TyreModel};

/// 컴파운드별 새 타이어 접지력 (소프트, 미디엄, 하드).
pub const SIM_MU: [f64; 3] = [1.0, 0.945, 0.897];
/// 컴파운드별 적정 온도.
pub const OPT_TEMP: [f64; 3] = [95.0, 100.0, 105.0];
/// 컴파운드별 수명: 기준 경기 거리에 대한 비율.
pub const LIFE: [f64; 3] = [0.35, 0.55, 0.8];
/// 수명이 끝나는 마모량. 1이면 완전히 닳은 것이다.
pub const END_WEAR: f64 = 0.8;
/// 짧은 경기에서 수명 계산에 쓰는 최소 랩 수.
pub const MIN_LAPS: u32 = 8;
/// 자유 주행의 기준 랩 수.
pub const FREE_LAPS: u32 = 20;

/// 타이어를 덜 데운 정도: 적정 온도에서 뺀다.
const COLD_START: f64 = 40.0;
/// 피트에서 새로 끼운 타이어.
const PIT_OUT: f64 = 25.0;
/// 웜업 바퀴를 건너뛰었을 때.
const PREWARM: f64 = 15.0;
/// 평소 레이스 속도의 `마찰 사용률 * sqrt(하중 비율)`.
const HEAT_REF: f64 = 0.42;
/// 평소 레이스 속도에서 가장 많이 닳는 바퀴의 가중치가 1이 되게 하는 값.
const WEAR_REF: f64 = 0.9;
/// 차가 서 있거나 느릴 때 식어 가는 온도.
const REST_TEMP: f64 = 45.0;

/// 차마다의 설정. [`TyreModel::sim`]에 들어 있다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimTyres {
    /// 온도와 마모 효과의 세기. F1과 도로 차는 1, 오프로드와 비행 차는 0.4.
    pub scale: f64,
    /// 온도가 따라가는 시정수 (s).
    pub tau: f64,
    /// 기준 경기 거리 (m).
    pub race_m: f64,
    /// 마모 배율. 0이면 닳지 않는다.
    pub wear_k: f64,
    /// 웜업 바퀴: 천천히 달려도 데워지게 한다.
    pub warming: bool,
    /// 비와 눈이 타이어를 식히는 정도.
    pub chill: f64,
}

/// 온도 상태 (HUD).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempState {
    Cold,
    Ok,
    Hot,
}

fn clamp01(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

fn smooth01(x: f64) -> f64 {
    let x = clamp01(x);
    x * x * (3.0 - 2.0 * x)
}

/// 온도에 따른 접지력 배율.
pub fn temp_grip(temp: f64, tyre: TyreId, scale: f64) -> f64 {
    let opt = OPT_TEMP[tyre as usize];
    let cold = 0.16 * smooth01((opt - 10.0 - temp) / 35.0);
    let hot = 0.12 * smooth01((temp - opt - 12.0) / 35.0);
    1.0 - scale * (cold + hot)
}

/// 마모에 따른 접지력 배율. 0.55까지는 조금, 그 뒤로는 급하게 떨어진다.
pub fn wear_grip(wear: f64, scale: f64) -> f64 {
    let loss = 0.08 * wear
        + 0.206 * smooth01((wear - 0.55) / 0.25)
        + 0.144 * clamp01((wear - END_WEAR) / (1.0 - END_WEAR));
    1.0 - scale * loss
}

pub fn temp_state(temp: f64, tyre: TyreId) -> TempState {
    let opt = OPT_TEMP[tyre as usize];
    if temp < opt - 17.0 {
        TempState::Cold
    } else if temp > opt + 18.0 {
        TempState::Hot
    } else {
        TempState::Ok
    }
}

impl SimTyres {
    /// 이 컴파운드가 수명을 다할 때까지의 거리 (m, 평소 속도).
    pub fn life_m(&self, tyre: TyreId) -> f64 {
        LIFE[tyre as usize] * self.race_m
    }

    /// 바퀴 하나의 접지력 배율 (컴파운드 기본값 `mu`를 포함, 새 소프트가 1).
    pub fn grip(&self, w: &Wheel, tyre: TyreId) -> f64 {
        SIM_MU[tyre as usize] * temp_grip(w.temp, tyre, self.scale) * wear_grip(w.wear, self.scale)
    }

    pub fn start_temp(&self, tyre: TyreId) -> f64 {
        OPT_TEMP[tyre as usize] - COLD_START
    }

    pub fn pit_temp(&self, tyre: TyreId) -> f64 {
        OPT_TEMP[tyre as usize] - PIT_OUT
    }

    pub fn prewarm_temp(&self, tyre: TyreId) -> f64 {
        OPT_TEMP[tyre as usize] - PREWARM
    }

    /// 물리 스텝 하나의 온도와 마모.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step(
        &self,
        w: &mut Wheel,
        tyre: TyreId,
        force: f64,
        load_share: f64,
        vs: f64,
        av: f64,
        off_track: bool,
        wears: bool,
        dt: f64,
    ) {
        let k = tyre as usize;
        let opt = OPT_TEMP[k];
        let util = (force / (2.0 * w.fz * w.mu + 1.0)).min(1.2);
        let share = load_share.clamp(0.3, 2.0);
        let work = util * share.sqrt();
        let slide = (w.slip - 1.1).clamp(0.0, 1.5);
        let moving = smooth01((av + vs - 3.0) / 22.0);
        let mut target = opt - 22.0 + 22.0 * (work / HEAT_REF).min(2.0) + 30.0 * slide;
        if self.warming {
            target = (target + 14.0).min(opt + 5.0);
        }
        target = REST_TEMP + (target - REST_TEMP) * moving - self.chill;
        // 웜업 중 자리에 선 차는 식지 않는다
        if self.warming && moving == 0.0 {
            return;
        }
        let tau = if target > w.temp {
            self.tau * if self.warming { 0.7 } else { 1.0 }
        } else {
            self.tau * 1.6
        };
        w.temp += (target - w.temp) * (dt / tau).min(1.0);
        w.core += (w.temp - w.core) * (dt / self.tau).min(1.0);
        if wears && !self.warming && self.wear_k > 0.0 {
            let hot = 1.0 + ((w.temp - opt - 12.0) / 25.0).clamp(0.0, 1.0);
            let off = if off_track { 2.0 } else { 1.0 };
            let weight = (0.35 + 1.3 * util) * share / WEAR_REF;
            let dist = (av + vs.min(20.0)) * dt;
            w.wear = (w.wear
                + self.wear_k * END_WEAR / self.life_m(tyre) * dist * weight * hot * off)
                .min(1.0);
        }
    }
}

impl TyreModel {
    /// 온도·마모 모델. `race_m`은 수명 계산의 기준 거리, `lap_m`은 한 바퀴 길이.
    pub fn sim(lap_m: f64, race_m: f64) -> TyreModel {
        TyreModel {
            // 트랙에 놓아도 온도를 올려 주지 않는다
            place_temp: f64::NEG_INFINITY,
            sim: Some(SimTyres {
                scale: 1.0,
                tau: (lap_m / 60.0 * 0.33).clamp(15.0, 40.0),
                race_m,
                wear_k: 1.0,
                warming: false,
                chill: 0.0,
            }),
            ..TyreModel::original()
        }
    }
}

impl Car {
    /// 지금 타이어의 접지력: 새 타이어를 데운 상태의 컴파운드 기본값이 1.
    /// 앞뒤 중 낮은 쪽. 원본 모델이면 1.
    pub fn tyre_grip(&self) -> f64 {
        let Some(sim) = self.tyre_model.sim else {
            return 1.0;
        };
        let g: [f64; 4] = std::array::from_fn(|i| sim.grip(&self.wh[i], self.tyre));
        ((g[0] + g[1]) / 2.0).min((g[2] + g[3]) / 2.0) / self.compound().mu
    }

    /// 가장 많이 닳은 바퀴 `(번호, 마모)`.
    pub fn worst_wear(&self) -> (usize, f64) {
        self.wh
            .iter()
            .enumerate()
            .map(|(i, w)| (i, w.wear))
            .fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a })
    }

    /// 모든 바퀴의 온도를 맞춘다.
    pub(crate) fn set_tyre_temp(&mut self, temp: f64) {
        for w in &mut self.wh {
            w.temp = temp;
            w.core = temp;
        }
    }
}
