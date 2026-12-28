//! 타이어 규칙 (`tyre_sim`): 피트 안내, HUD 값, AI의 피트 전략과 피트 차로 운전.

use super::*;
use crate::jsmath::{atan, max, min, smooth};
use crate::tyre::{temp_state, TempState, END_WEAR, FREE_LAPS, LIFE, MIN_LAPS};
use crate::vehicles::TyreModel;

/// 피트 차로 제한 속도 (m/s).
const PIT_SPEED: f64 = 22.0;
/// AI가 들어가는 차로: 트랙 가장자리에서 바깥으로 (m).
const LANE: f64 = 9.0;
/// 안내를 내는 마모: 곧, 지금.
const WEAR_SOON: f64 = 0.55;
const WEAR_NOW: f64 = 0.7;
/// 안내를 내는 손상: 곧, 지금.
const DMG_SOON: f64 = 0.35;
const DMG_NOW: f64 = 0.6;

/// 피트에 들어오라는 이유.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PitReason {
    /// `wheel`: 가장 많이 닳은 바퀴 (0 앞왼쪽, 1 앞오른쪽, 2 뒤왼쪽, 3 뒤오른쪽).
    Wear {
        wheel: u8,
        percent: u8,
    },
    Damage {
        percent: u8,
    },
}

/// AI의 피트 정비 진행.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PitStop {
    /// 새로 끼울 타이어.
    pub tyre: TyreId,
    /// 서는 곳 (출발선 기준 s, m).
    pub box_s: f64,
    /// 정비를 마쳤는지.
    pub served: bool,
    /// 정비한 시간.
    pub t: f64,
    stuck: f64,
}

/// 차마다의 타이어 상태 ([`Entry::tyre`]).
#[derive(Debug, Clone, Default)]
pub struct TyreRace {
    /// 보낸 안내: 0 없음, 1 곧, 2 지금.
    pub advice: u8,
    /// 지난 한 랩에 늘어난 마모. 아직 모르면 0.
    pub per_lap: f64,
    /// AI가 피트에 들어가는 중.
    pub pit: Option<PitStop>,
    /// AI가 마친 피트 정비 수.
    pub stops: u32,
    lap: u32,
    lap_wear: f64,
}

/// HUD의 바퀴 하나.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WheelHud {
    pub temp: f64,
    pub state: TempState,
    /// 0..1. 0.8이면 수명이 끝난 것이다.
    pub wear: f64,
    /// 0..1. 새 타이어를 데운 상태가 1.
    pub grip: f64,
}

/// HUD의 타이어 정보.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TyreHud {
    pub compound: TyreId,
    pub wheels: [WheelHud; 4],
    /// 지금 접지력 (%).
    pub grip_pct: f64,
    /// 수명까지 남은 랩. 닳지 않는 모드면 없음.
    pub laps_left: Option<f64>,
}

/// 낮아진 접지력(`k`는 속도 배율)에서의 한계 속도. 앞의 코너까지 제동 거리를 본다.
pub(crate) fn grip_limit(t: &Track, prof: &[f32], i: usize, k: f64, decel: f64) -> f64 {
    let n = prof.len();
    [0.0, 15.0, 35.0, 60.0, 95.0, 140.0, 200.0, 280.0]
        .into_iter()
        .map(|d: f64| {
            let p = f64::from(prof[(i + (d / t.ds) as usize) % n]) * k;
            (p * p + 2.0 * decel * k * d).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}

fn wheel_name(w: u8) -> &'static str {
    ["앞왼쪽", "앞오른쪽", "뒤왼쪽", "뒤오른쪽"][usize::from(w % 4)]
}

impl World {
    /// 새 차에 타이어 모델을 단다.
    pub(crate) fn fit_tyre_model(&mut self, i: usize) {
        if !self.options.tyre_sim {
            return;
        }
        let len = self.track.len;
        let dirt = crate::physics::m::truthy(self.track.dirt);
        let laps = match self.options.mode {
            GameMode::Race => self.options.laps.max(MIN_LAPS),
            _ => FREE_LAPS,
        };
        let time = self.options.mode == GameMode::Time;
        let c = &mut self.cars[i];
        c.tyre_model = TyreModel::sim(len, len * f64::from(laps));
        let mild =
            dirt || c.d.push.is_some() || c.d.fly.is_some() || c.spec.off.is_some_and(|o| o > 0.0);
        let s = c.tyre_model.sim.as_mut().expect("sim");
        if mild {
            s.scale = 0.4;
            s.wear_k = 0.5;
        }
        if time {
            s.wear_k = 0.0;
        }
        let temp = if time {
            s.prewarm_temp(c.tyre)
        } else {
            s.start_temp(c.tyre)
        };
        c.set_tyre_temp(temp);
    }

    /// HUD에 보일 타이어 상태. `tyre_sim`이 꺼져 있거나 그런 차가 없으면 없다.
    pub fn tyre_hud(&self, id: usize) -> Option<TyreHud> {
        let i = self.index_of(id)?;
        let c = &self.cars[i];
        let sim = c.tyre_model.sim?;
        let mu = c.compound().mu;
        Some(TyreHud {
            compound: c.tyre,
            wheels: std::array::from_fn(|k| {
                let w = &c.wh[k];
                WheelHud {
                    temp: w.temp,
                    state: temp_state(w.temp, c.tyre),
                    wear: w.wear,
                    grip: sim.grip(w, c.tyre) / crate::tyre::SIM_MU[c.tyre as usize],
                }
            }),
            grip_pct: c.tyre_grip() * mu / crate::tyre::SIM_MU[c.tyre as usize] * 100.0,
            laps_left: (sim.wear_k > 0.0)
                .then(|| max(0.0, END_WEAR - c.worst_wear().1) / self.wear_per_lap(i)),
        })
    }

    /// 한 랩에 늘어나는 마모 (가장 많이 닳는 바퀴).
    fn wear_per_lap(&self, i: usize) -> f64 {
        let measured = self.entries[i].tyre.per_lap;
        if measured > 0.0 {
            return measured;
        }
        let c = &self.cars[i];
        c.tyre_model.sim.map_or(1e-9, |s| {
            max(
                1e-9,
                s.wear_k * END_WEAR * self.track.len / s.life_m(c.tyre),
            )
        })
    }

    /// `laps`바퀴를 버틸 수 있는 가장 부드러운 타이어.
    fn compound_for(&self, i: usize, laps: f64) -> TyreId {
        let Some(s) = self.cars[i].tyre_model.sim else {
            return self.cars[i].tyre;
        };
        let need = laps * self.track.len * s.wear_k;
        TyreId::ALL
            .into_iter()
            .find(|&t| LIFE[t as usize] * s.race_m * 1.05 >= need)
            .unwrap_or(TyreId::Hard)
    }

    /// 지금부터 남은 랩 (결승선 기준, 소수).
    fn laps_to_go(&self, i: usize) -> f64 {
        if self.options.mode != GameMode::Race {
            return f64::from(FREE_LAPS);
        }
        let e = &self.entries[i];
        let s = self.track.s_signed(self.cars[i].loc.i);
        let done = f64::from(e.laps)
            + if e.started {
                (s / self.track.len).rem_euclid(1.0)
            } else {
                min(0.0, s / self.track.len)
            };
        max(0.0, f64::from(self.options.laps) - done)
    }

    /// 몇 틱마다: 랩 마모 기록, AI의 피트 결정, 플레이어 안내.
    pub(crate) fn tyre_tick(&mut self) {
        for i in 0..self.cars.len() {
            if !self.entries[i].racer {
                continue;
            }
            let wear = self.cars[i].worst_wear().1;
            let e = &mut self.entries[i];
            if e.laps != e.tyre.lap {
                let used = wear - e.tyre.lap_wear;
                // 피트에 다녀온 랩은 쓰지 않는다
                if used > 0.0 && e.laps == e.tyre.lap + 1 && e.tyre.lap > 0 {
                    e.tyre.per_lap = used;
                }
                e.tyre.lap = e.laps;
                e.tyre.lap_wear = wear;
            }
            if wear < e.tyre.lap_wear {
                e.tyre.lap_wear = wear;
            }
            self.pit_decide(i);
        }
        self.pit_advice();
    }

    /// AI: 피트 차로 앞에서 들어갈지 정한다.
    fn pit_decide(&mut self, i: usize) {
        if self.options.mode != GameMode::Race
            || self.cars[i].driver != DriverKind::Ai
            || self.cars[i].far
        {
            return;
        }
        let e = &self.entries[i];
        if e.driver.is_none() || e.tyre.pit.is_some() || e.finished != 0 || e.out || self.done {
            return;
        }
        let s = self.track.s_signed(self.cars[i].loc.i);
        let a = self.track.pit.a;
        if !(s > a - 340.0 && s < a - 180.0) {
            return;
        }
        let c = &self.cars[i];
        let Some(sim) = c.tyre_model.sim else { return };
        let rem = self.laps_to_go(i);
        if rem < 1.2 {
            return;
        }
        // 선수마다 다른 기준으로 들어간다
        let g = f64::from(e.grid.unwrap_or(0));
        let v = sin(g * 37.3 + 1.7) * 0.5 + 0.5;
        let wear = c.worst_wear().1;
        let worn =
            sim.wear_k > 0.0 && wear > 0.6 + 0.14 * v && wear + self.wear_per_lap(i) * rem > 0.9;
        let broken = c.damage > 0.45 + 0.2 * v;
        if !worn && !broken {
            return;
        }
        let tyre = self.compound_for(i, rem);
        let box_s = -96.0 + f64::from(e.grid.unwrap_or(0) % 10) * 13.0;
        self.entries[i].tyre.pit = Some(PitStop {
            tyre,
            box_s,
            served: false,
            t: 0.0,
            stuck: 0.0,
        });
    }

    /// 피트 차로에 관한 일을 그만둔다.
    pub(crate) fn pit_abort(&mut self, i: usize) {
        self.entries[i].tyre.pit = None;
        self.entries[i].halt = 0;
        self.entries[i].halt_d = None;
        self.cars[i].pit_lane = false;
        if let Some(d) = self.entries[i].driver.as_mut() {
            d.limit = 1e9;
        }
    }

    /// 피트에 들어가는 AI 한 틱.
    pub(crate) fn drive_pit(&mut self, i: usize, h: f64) {
        let t = self.track.clone();
        let p = t.pit;
        let mut stop = self.entries[i].tyre.pit.expect("pit stop");
        let k = self.cars[i].loc.i;
        let s = t.s_signed(k);
        let entry = p.a - 65.0;
        let exit = p.b + 75.0;
        if !self.cars[i].pit_lane {
            if s >= entry && s < p.a - 30.0 {
                self.cars[i].pit_lane = true;
            } else {
                // 다가가는 중: 평소처럼 몰면서 속도를 줄이고 피트 쪽으로 붙는다
                let w = f64::from(if p.side > 0.0 { t.wl[k] } else { t.wr[k] });
                if s > entry || s < p.a - 700.0 {
                    self.pit_abort(i);
                } else {
                    self.entries[i].halt = 2;
                    self.entries[i].halt_d = Some(p.side * (w - 1.3));
                    if let Some(d) = self.entries[i].driver.as_mut() {
                        d.limit = (PIT_SPEED * PIT_SPEED + 2.0 * 11.0 * (entry - s)).sqrt();
                    }
                }
                self.drive_ai(i, h);
                return;
            }
        }
        if s > exit {
            let line = f64::from(t.line[k]);
            let d = self.cars[i].loc.d - line;
            if let Some(dr) = self.entries[i].driver.as_mut() {
                dr.off = d;
                dr.off_v = 0.0;
                dr.want = d;
                dr.ext = 0.0;
                dr.stuck = 0.0;
                dr.tried = 0;
            }
            self.pit_abort(i);
            self.drive_ai(i, h);
            return;
        }
        let w_at = |j: usize| f64::from(if p.side > 0.0 { t.wl[j] } else { t.wr[j] });
        let path = |j: usize| {
            let s = t.s_signed(j);
            let w = w_at(j);
            let inn = smooth(entry, p.a - 12.0, s);
            let out = smooth(p.b + 8.0, p.b + 68.0, s);
            p.side * (w - 1.3 + (LANE + 1.3) * inn - (LANE + 2.0) * out)
        };
        let c = &mut self.cars[i];
        let v = max(c.v_f, 0.0);
        let look = 6.0 + v * 0.35;
        let fi = k as f64 + crate::physics::m::or(c.loc.f, 0.0) + look / t.ds;
        let target = t.at(fi, path(t.idx(fi as i64)));
        let (dx, dz) = (target.x - c.p[0], target.z - c.p[2]);
        let r = c.r;
        let lx = dx * r[0] + dz * r[6];
        let kap = 2.0 * lx / max(1.0, dx * dx + dz * dz);
        let st = (atan(kap * (c.d.a + c.d.b)) / (c.spec.lock * std::f64::consts::PI / 180.0))
            .clamp(-1.0, 1.0);
        c.steer += (st - c.steer).clamp(-h * 6.5, h * 6.5);
        let mut vt = PIT_SPEED;
        if !stop.served {
            let left = stop.box_s - s;
            vt = if left > 0.6 {
                min(vt, (2.0 * 6.0 * left).sqrt() + 0.6)
            } else {
                0.0
            };
        }
        let ev = vt - v;
        c.thr = if vt > 0.0 {
            (ev * 0.25 + 0.08).clamp(0.0, 0.55)
        } else {
            0.0
        };
        c.brk = if vt > 0.0 {
            (-ev * 0.3).clamp(0.0, 1.0)
        } else {
            1.0
        };
        c.boost = false;
        c.aero_cmd = 0.0;
        if c.gear < 1 {
            c.gear = 1;
        }
        if !stop.served && vt == 0.0 && v < 1.2 {
            stop.t += h;
            stop.stuck = 0.0;
            if stop.t > 2.4 + c.damage * 3.5 {
                if c.damage > 0.02 || c.lost.contains(&true) {
                    c.repair();
                }
                c.set_tyre(stop.tyre);
                c.soc = c.spec.battery;
                stop.served = true;
                self.entries[i].tyre.stops += 1;
                self.entries[i].tyre.per_lap = 0.0;
                self.entries[i].tyre.lap_wear = 0.0;
            }
        } else if v < 0.6 {
            // 걸렸으면 차로 위에 다시 놓는다
            stop.stuck += h;
            if stop.stuck > 4.0 {
                stop.stuck = 0.0;
                let at = t.idx(k as i64 + 3);
                c.place(&*t, at as f64, path(at), 20.0);
            }
        } else {
            stop.stuck = 0.0;
        }
        self.entries[i].tyre.pit = Some(stop);
    }

    /// 플레이어에게 피트에 들어올 때를 알린다. 화면에 띄울지는 UI가 정한다.
    fn pit_advice(&mut self) {
        if self.options.mode == GameMode::Time {
            return;
        }
        for pi in 0..self.players.len() {
            if self.players[pi].mode != PlayerMode::Drive {
                continue;
            }
            let Some(id) = self.players[pi].car else {
                continue;
            };
            let Some(i) = self.index_of(id) else { continue };
            if self.cars[i].tyre_model.sim.is_none() || self.cars[i].air != 0 {
                continue;
            }
            let c = &self.cars[i];
            let (wheel, wear) = c.worst_wear();
            let damage = c.damage;
            // 새 타이어를 끼우고 고치면 다시 알릴 수 있다
            if wear < WEAR_SOON - 0.15 && damage < DMG_SOON - 0.15 {
                self.entries[i].tyre.advice = 0;
                continue;
            }
            let e = &self.entries[i];
            let in_lane = self.in_pit(i);
            if e.finished != 0 || in_lane {
                continue;
            }
            let race = self.options.mode == GameMode::Race;
            let rem = self.laps_to_go(i);
            // 마지막 랩이거나 끝까지 버틸 수 있으면 들어올 이유가 없다
            if race && (self.done || rem <= 1.05) {
                continue;
            }
            let gain = !race || wear + self.wear_per_lap(i) * rem > 0.88;
            let level = |v: f64, soon: f64, now: f64| {
                if v >= now {
                    2
                } else {
                    u8::from(v >= soon)
                }
            };
            let lw = if gain {
                level(wear, WEAR_SOON, WEAR_NOW)
            } else {
                0
            };
            let ld = level(damage, DMG_SOON, DMG_NOW);
            let lv = lw.max(ld);
            if lv <= e.tyre.advice {
                continue;
            }
            let percent = |v: f64| round(v * 100.0) as u8;
            let reason = if ld >= lw {
                PitReason::Damage {
                    percent: percent(damage),
                }
            } else {
                PitReason::Wear {
                    wheel: wheel as u8,
                    percent: percent(wear),
                }
            };
            let compound = self.compound_for(i, max(0.0, rem - 1.0));
            let what = match reason {
                PitReason::Damage { percent } => format!("차량 손상 {percent}%"),
                PitReason::Wear { wheel, percent } => {
                    format!("{} 타이어 마모 {percent}%", wheel_name(wheel))
                }
            };
            let when = if lv == 2 {
                "이번 랩에 피트인하세요"
            } else {
                "곧 피트인이 필요해요"
            };
            let text = format!("{what}. {when} (추천: {})", compound.compound().name);
            self.entries[i].tyre.advice = lv;
            let kind = if lv == 2 {
                EventKind::PitNow {
                    car: id,
                    reason,
                    compound,
                    text,
                }
            } else {
                EventKind::PitSoon {
                    car: id,
                    reason,
                    compound,
                    text,
                }
            };
            self.emit_who(pi as u8, kind);
        }
    }
}
