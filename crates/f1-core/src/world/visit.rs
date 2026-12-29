//! 도시 둘레의 서킷에서 재는 랩과, 물에 빠진 차.

use super::*;
use crate::city::SEA;

/// 서킷 안에 있는 플레이어의 랩.
#[derive(Debug, Clone, Default)]
pub struct Visit {
    /// `City::circuits`의 번호.
    pub circuit: usize,
    /// 재고 있는 랩의 시간.
    pub lap: Option<f64>,
    pub valid: bool,
    pub last: Option<f64>,
    pub best: Option<f64>,
    /// 다음에 지날 사분의 일 구간.
    mark: usize,
    s: f64,
}

/// 물에 뜬 시간과 다 가라앉을 때까지.
const FLOAT: f64 = 1.3;
const SINK: f64 = 2.8;

fn clock(t: f64) -> String {
    let m = (t / 60.0).floor();
    format!("{m}:{:06.3}", t - m * 60.0)
}

impl World {
    pub(crate) fn visit_tick(&mut self, h: f64) {
        let Some(city) = self.track.city.clone().filter(|c| !c.circuits.is_empty()) else {
            return;
        };
        self.visits.resize(self.players.len(), None);
        for n in 0..self.players.len() {
            let car = self.players[n].car.and_then(|id| self.car(id));
            let here = car.and_then(|c| {
                city.circuits.iter().enumerate().find_map(|(k, q)| {
                    let o = q.on_course(c.p[0], c.p[2], c.p[1])?;
                    Some((k, o, c.speed))
                })
            });
            let Some((k, o, speed)) = here else {
                self.visits[n] = None;
                continue;
            };
            let t = &city.circuits[k].track;
            let s = f64::from(t.s[o.i]) + o.f * f64::from(t.seg[o.i]);
            let mut v = match self.visits[n].take() {
                Some(v) if v.circuit == k => v,
                _ => Visit {
                    circuit: k,
                    s,
                    ..Visit::default()
                },
            };
            if let Some(lap) = &mut v.lap {
                *lap += h;
            }
            if o.e > 1.6 {
                v.valid = false;
            }
            let mut say = None;
            if v.s > t.len - 90.0 && s < 90.0 {
                // 선을 지난 뒤의 시간은 새 랩의 것이다
                let past = s / speed.max(1.0);
                if let Some(lap) = v.lap.filter(|_| v.mark >= 4) {
                    let time = lap - past;
                    let fast = v.valid && v.best.is_none_or(|b| time < b);
                    if fast {
                        v.best = Some(time);
                    }
                    v.last = Some(time);
                    say = Some(format!(
                        "{} 랩 {}{}",
                        t.meta.name,
                        clock(time),
                        if fast {
                            " · 오늘 최고"
                        } else if v.valid {
                            ""
                        } else {
                            " · 트랙 이탈"
                        }
                    ));
                } else if v.lap.is_none() {
                    say = Some(format!("{} 랩 측정을 시작합니다", t.meta.name));
                }
                v.lap = Some(past);
                v.valid = true;
                v.mark = 1;
            } else if v.s < 90.0 && s > t.len - 90.0 {
                // 거꾸로 넘어갔다
                v.lap = None;
                v.mark = 0;
            } else if v.lap.is_some() && (s / t.len * 4.0) as usize == v.mark {
                v.mark += 1;
            }
            v.s = s;
            self.visits[n] = Some(v);
            if let Some(m) = say {
                self.as_player(n, |w| w.msg(&m));
            }
        }
    }

    /// 물에 빠진 차는 잠깐 떴다가 가라앉고, 길 위로 돌아온다.
    pub(crate) fn sink(&mut self, i: usize, h: f64) {
        let id = self.cars[i].id;
        let c = &mut self.cars[i];
        if c.kin || c.towed || c.air != 0 {
            return;
        }
        if c.p[1] > SEA + 0.25 {
            if c.p[1] > SEA + 0.9 {
                self.wet.retain(|w| w.0 != id);
            }
            return;
        }
        let (x, z) = (c.p[0], c.p[2]);
        if crate::city::land(x, z, crate::city::unwarp(x, z)[1])[0] > SEA - 0.6 {
            return;
        }
        let k = match self.wet.iter().position(|w| w.0 == id) {
            Some(k) => k,
            None => {
                self.wet.push((id, 0.0));
                self.wet.len() - 1
            }
        };
        self.wet[k].1 += h;
        let time = self.wet[k].1;
        let drag = (1.0 - 1.6 * h).max(0.0);
        for q in 0..3 {
            c.v[q] *= drag;
            c.w[q] *= drag;
        }
        let want = if time < FLOAT { SEA - 0.05 } else { SEA - 3.0 };
        let rise = ((want - c.p[1]) * 1.8).clamp(-1.3, 2.0);
        c.v[1] += (rise - c.v[1]) * (9.0 * h).min(1.0);
        if time < SINK {
            return;
        }
        self.wet.swap_remove(k);
        self.reset_at(i);
        if self.own(id) {
            let n = self.players.iter().position(|p| p.car == Some(id));
            self.as_player(n.unwrap_or(0), |w| w.msg("차를 물에서 건져 왔습니다"));
        }
    }

    /// 쫓기는 사람이 서킷 구역에 들어갔는지. 경찰은 따라 들어가지 않는다.
    pub(super) fn on_circuit(&self, p: [f64; 3]) -> bool {
        let Some(c) = &self.track.city else {
            return false;
        };
        c.circuits
            .iter()
            .any(|q| q.on_course(p[0], p[2], p[1]).is_some())
    }
}
