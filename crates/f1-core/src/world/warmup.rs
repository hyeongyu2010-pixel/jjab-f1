//! 웜업 바퀴 (`warmup_lap`): 출발 순서대로 한 바퀴 돌고 자기 자리에 선 뒤
//! 평소의 출발 절차를 시작한다. 그동안 손상과 랩 계산은 없다.

use super::*;
use crate::jsmath::{max, min};

/// 차마다의 웜업 상태 ([`Entry::warm`]).
#[derive(Debug, Clone, Copy, Default)]
pub struct WarmState {
    /// 자기 자리에서부터 달린 거리 (m).
    pub dist: f64,
    /// 한 바퀴를 마치고 자리에 섰는지.
    pub parked: bool,
    last: usize,
    over: f64,
    slow: f64,
    lost: f64,
}

/// 출발 자리 `g`의 출발선 기준 거리 (m, 음수).
fn slot_s(g: u32) -> f64 {
    -(9.0 + (f64::from(g.max(1)) - 1.0) * 8.0)
}

impl World {
    /// 이 경기에서 웜업 바퀴를 하는지: 레이스이고 포장 서킷일 때.
    pub(crate) fn wants_warmup(&self) -> bool {
        self.options.warmup_lap
            && self.options.mode == GameMode::Race
            && !crate::physics::m::truthy(self.track.dirt)
    }

    /// 출발 자리의 차를 순서대로 내보낸다.
    pub(crate) fn start_warmup(&mut self) {
        self.phase = Phase::Warmup;
        self.warm_t = 0.0;
        let mut order: Vec<usize> = (0..self.cars.len())
            .filter(|&i| self.entries[i].racer)
            .collect();
        order.sort_by_key(|&i| self.entries[i].grid);
        for (k, i) in order.into_iter().enumerate() {
            let c = &mut self.cars[i];
            self.entries[i].warm = WarmState {
                last: c.loc.i,
                ..WarmState::default()
            };
            self.entries[i].go_t = 1.0 + k as f64 * 0.7;
            if let Some(s) = c.tyre_model.sim.as_mut() {
                s.warming = true;
            }
        }
        for pi in 0..self.players.len() {
            self.emit_who(
                pi as u8,
                EventKind::Msg(
                    "웜업 바퀴: 순서를 지키며 한 바퀴 돌아 내 자리로 돌아오세요 (건너뛰기 가능)"
                        .to_string(),
                ),
            );
        }
    }

    /// 웜업 바퀴에서 `n`번 플레이어가 자리까지 남은 거리 (m). 웜업이 아니면 없다.
    pub fn warmup_left(&self, n: usize) -> Option<f64> {
        if self.phase != Phase::Warmup {
            return None;
        }
        let i = self.index_of(self.players.get(n)?.me)?;
        let w = &self.entries[i].warm;
        Some(if w.parked {
            0.0
        } else {
            max(0.0, self.track.len - w.dist)
        })
    }

    /// 웜업 바퀴를 건너뛴다: 모두 자리에 세우고 타이어를 같은 예열 온도로 맞춘다.
    /// 온라인에서 방장이 아니면 내 차만 자리로 간다.
    pub fn skip_warmup(&mut self) {
        if self.phase != Phase::Warmup {
            return;
        }
        if self.net.as_ref().is_some_and(|n| n.me != n.sh) {
            let me = self.players[0].me;
            if let Some(i) = self.index_of(me) {
                self.park(i);
                self.prewarm(i);
            }
            return;
        }
        for i in 0..self.cars.len() {
            if self.entries[i].racer {
                self.prewarm(i);
            }
        }
        self.finish_warmup();
    }

    fn prewarm(&mut self, i: usize) {
        let c = &mut self.cars[i];
        if let Some(s) = c.tyre_model.sim {
            let temp = s.prewarm_temp(c.tyre);
            c.set_tyre_temp(temp);
        }
    }

    /// 차를 자기 출발 자리에 세운다.
    fn park(&mut self, i: usize) {
        let g = self.entries[i].grid.unwrap_or(1);
        if !self.cars[i].far {
            self.grid_slot(i, g as usize);
            let c = &mut self.cars[i];
            c.w = [0.0; 3];
            c.thr = 0.0;
            c.brk = 1.0;
        }
        let k = self.cars[i].loc.i;
        let e = &mut self.entries[i];
        e.last_i = k;
        e.go_t = 0.0;
        e.halt = 0;
        e.halt_d = None;
        e.warm.parked = true;
        if let Some(d) = e.driver.as_mut() {
            d.limit = 1e9;
            d.weave = 0.0;
            d.stuck = 0.0;
            d.tried = 0;
            d.t = 0.0;
            d.off = self.cars[i].loc.d - f64::from(self.track.line[k]);
            d.off_v = 0.0;
        }
    }

    /// 모두 자리에 세우고 출발 절차를 시작한다.
    pub(crate) fn finish_warmup(&mut self) {
        if self.phase != Phase::Warmup {
            return;
        }
        for i in 0..self.cars.len() {
            if !self.entries[i].racer {
                continue;
            }
            if !self.entries[i].warm.parked {
                self.park(i);
            }
            let c = &mut self.cars[i];
            c.hold = true;
            c.soc = c.spec.battery;
            c.lap_harv = 0.0;
            if let Some(s) = c.tyre_model.sim.as_mut() {
                s.warming = false;
            }
            self.entries[i].ds = None;
        }
        self.phase = Phase::Grid;
        self.light_t = 0.0;
        self.lights = 0;
    }

    /// 온라인 방장: 모든 참가 차가 자리에 섰는지. 참이면 [`crate::snapshot::NetRace::go`]를
    /// 정해 보낸다.
    pub fn net_warmup_done(&self) -> bool {
        self.phase == Phase::Warmup
            && self
                .entries
                .iter()
                .all(|e| !e.racer || e.warm.parked || e.out)
    }

    /// 한 틱: 달린 거리, 도착, 플레이어 벌칙 없는 복귀.
    pub(crate) fn warmup_tick(&mut self, h: f64) {
        self.warm_t += h;
        let t = self.track.clone();
        let n = t.n as f64;
        // (출발 순서, 출발선 기준 진행 거리, 도착)
        let mut at: Vec<(u32, f64, bool)> = Vec::with_capacity(self.cars.len());
        for i in 0..self.cars.len() {
            if !self.entries[i].racer {
                continue;
            }
            let k = self.cars[i].loc.i;
            let w = &mut self.entries[i].warm;
            let mut d = k as f64 - w.last as f64;
            if d > n / 2.0 {
                d -= n;
            }
            if d < -n / 2.0 {
                d += n;
            }
            w.last = k;
            // 위치가 크게 튄 것(복귀)은 세지 않는다
            if d.abs() * t.ds < 40.0 {
                w.dist += d * t.ds;
            }
            let g = self.entries[i].grid.unwrap_or(1);
            let w = self.entries[i].warm;
            at.push((g, w.dist + slot_s(g), w.parked));
        }
        at.sort_by_key(|a| a.0);
        let waiting_ai = (0..self.cars.len()).any(|i| {
            self.entries[i].racer
                && !self.entries[i].warm.parked
                && !self.own(self.cars[i].id)
                && !self.cars[i].far
        });
        for i in 0..self.cars.len() {
            if !self.entries[i].racer || self.entries[i].warm.parked || self.cars[i].far {
                continue;
            }
            let id = self.cars[i].id;
            let g = self.entries[i].grid.unwrap_or(1);
            let rem = t.len - self.entries[i].warm.dist;
            let speed = self.cars[i].speed;
            let own = self.players.iter().position(|p| p.car == Some(id));
            if rem < -6.0 || rem < if own.is_some() { 4.0 } else { 2.5 } && speed < 9.0 {
                self.park(i);
                continue;
            }
            let Some(pi) = own else {
                // 벽에 걸린 AI는 다시 놓는다
                let w = &mut self.entries[i].warm;
                w.lost = if speed < 0.5 && self.cars[i].driver == DriverKind::Ai {
                    w.lost + h
                } else {
                    0.0
                };
                if w.lost > 20.0 {
                    w.lost = 0.0;
                    self.reset_at(i);
                }
                continue;
            };
            let pos = self.entries[i].warm.dist + slot_s(g);
            let ahead = at.iter().rev().find(|a| a.0 < g);
            let k = self.cars[i].loc.i;
            let edge = f64::from(if self.cars[i].loc.d > 0.0 {
                t.wl[k]
            } else {
                t.wr[k]
            });
            let off = self.cars[i].loc.d.abs() > edge + 12.0 || self.cars[i].v_f < -4.0;
            let over = ahead.is_some_and(|a| !a.2 && pos > a.1 + 6.0);
            let behind = ahead.map_or(speed < 6.0 && self.warm_t > 8.0, |a| {
                a.1 - pos > 220.0 && speed < 28.0
            }) || !waiting_ai && speed < 14.0 && rem > 60.0;
            let w = &mut self.entries[i].warm;
            let warned = w.over > 2.0;
            w.over = if over { w.over + h } else { 0.0 };
            w.slow = if behind { w.slow + h } else { 0.0 };
            w.lost = if off { w.lost + h } else { 0.0 };
            let why = if w.over > 7.0 {
                Some("추월이 계속돼 내 자리로 옮겼어요")
            } else if w.slow > 12.0 {
                Some("너무 느려서 내 자리로 옮겼어요")
            } else if w.lost > 5.0 {
                Some("코스를 벗어나 내 자리로 옮겼어요")
            } else {
                None
            };
            let warn = !warned && w.over > 2.0;
            if let Some(m) = why {
                self.park(i);
                self.prewarm(i);
                self.emit_who(pi as u8, EventKind::Msg(m.to_string()));
            } else if warn {
                self.emit_who(
                    pi as u8,
                    EventKind::Msg("웜업 중에는 추월할 수 없어요. 순서를 지키세요".to_string()),
                );
            }
        }
        if self.net.is_none() {
            let all = self
                .entries
                .iter()
                .all(|e| !e.racer || e.warm.parked || e.out);
            if all || self.warm_t > t.len / 15.0 + 60.0 {
                self.finish_warmup();
            }
        }
    }

    /// 웜업 중인 AI 한 틱: 앞차를 따라가며 지그재그와 제동으로 타이어를 데운다.
    pub(crate) fn drive_warm(&mut self, i: usize, h: f64) {
        if self.entries[i].warm.parked {
            let c = &mut self.cars[i];
            c.thr = 0.0;
            c.brk = 1.0;
            return;
        }
        let t = self.track.clone();
        let g = self.entries[i].grid.unwrap_or(1);
        let pos = self.entries[i].warm.dist + slot_s(g);
        let rem = t.len - self.entries[i].warm.dist;
        // 바로 앞 순서의 차
        let ahead = (0..self.cars.len())
            .filter(|&j| {
                let e = &self.entries[j];
                e.racer && !e.out && e.grid.is_some_and(|x| x < g)
            })
            .max_by_key(|&j| self.entries[j].grid);
        let k = self.cars[i].loc.i;
        let side = if g % 2 == 1 { 1.0 } else { -1.0 };
        let slot_d = side * min(3.2, f64::from(t.wl[0]) * 0.5);
        let phase = self.warm_t * 2.3 + f64::from(g) * 1.3;
        let Some(mut d) = self.entries[i].driver.take() else {
            return;
        };
        let prof = f64::from(d.prof[t.idx(k as i64 + round(20.0 / t.ds) as i64)]);
        let mut lim = min(58.0, prof * 0.62);
        lim *= 1.0 - 0.18 * max(0.0, sin(phase * 0.45));
        if let Some(j) = ahead.filter(|&j| !self.entries[j].warm.parked) {
            let ga = self.entries[j].grid.unwrap_or(1);
            let gap = self.entries[j].warm.dist + slot_s(ga) - pos;
            lim = min(lim, max(0.0, self.cars[j].speed + (gap - 14.0) * 0.6));
        }
        lim = min(lim, (2.0 * 5.0 * max(0.0, rem - 0.8)).sqrt() + 0.5);
        d.limit = lim;
        d.weave = if rem > 250.0 && self.cars[i].speed > 12.0 {
            sin(phase) * 1.1
        } else {
            0.0
        };
        // 자리에 가까우면 자리 쪽으로
        if rem < 90.0 {
            self.entries[i].halt = 2;
            self.entries[i].halt_d = Some(slot_d);
        }
        d.stuck = 0.0;
        d.tried = 0;
        d.halt = self.entries[i].halt;
        d.halt_d = self.entries[i].halt_d;
        // 순서를 지키므로 교통은 보지 않는다
        d.update(
            &mut self.cars[i],
            &t,
            h,
            None::<std::iter::Empty<Obstacle<'_>>>,
        );
        let c = &mut self.cars[i];
        if lim < 0.6 {
            c.thr = 0.0;
            c.brk = 1.0;
        }
        self.entries[i].driver = Some(d);
    }
}
