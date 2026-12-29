//! 랩과 기록, 순위, 후류, 피트 정비, 복귀와 리타이어.

use super::*;
use crate::jsmath::{max, min};

impl World {
    /// 후류(슬립스트림)와 더티 에어.
    pub(crate) fn wake(&mut self) {
        let t = self.track.clone();
        for i in 0..self.cars.len() {
            let c = &self.cars[i];
            let mut f = 0.0;
            if c.v_f > 25.0 {
                for o in &self.cars {
                    if o.id == c.id || o.pit_lane || o.v_f < 25.0 || o.air != 0 || c.air != 0 {
                        continue;
                    }
                    let mut g = (o.loc.i as f64 - c.loc.i as f64) * t.ds;
                    if g < -t.len / 2.0 {
                        g += t.len;
                    }
                    if !(3.0..=75.0).contains(&g) {
                        continue;
                    }
                    let l = (o.loc.d - c.loc.d).abs();
                    if l > 2.4 {
                        continue;
                    }
                    f = max(f, (1.0 - l / 2.4) * (1.0 - g / 75.0));
                }
            }
            let c = &mut self.cars[i];
            c.wake_d += (1.0 - 0.34 * f - c.wake_d) * 0.2;
            c.wake_l += (1.0 - 0.2 * f - c.wake_l) * 0.2;
        }
    }

    pub(crate) fn scoring(&mut self, h: f64) {
        let t = self.track.clone();
        let n = t.n as i64;
        let half = n as f64 / 2.0;
        for k in 0..self.cars.len() {
            if !self.entries[k].racer || self.cars[k].far {
                continue;
            }
            let id = self.cars[k].id;
            let own = self.own(id);
            let c = &self.cars[k];
            let e = &mut self.entries[k];
            e.lap_t += h;
            let i = c.loc.i as i64;
            let d = i - e.last_i as i64;
            let lap: i64 = if (d as f64) < -half {
                1
            } else if d as f64 > half {
                -1
            } else {
                0
            };
            e.last_i = c.loc.i;
            e.raw += lap;
            if e.flew {
                let g = if (d as f64) < -half {
                    d + n
                } else if d as f64 > half {
                    d - n
                } else {
                    d
                };
                let lim = f64::from(if c.loc.d > 0.0 {
                    t.bl[c.loc.i]
                } else {
                    t.br[c.loc.i]
                });
                if g > 0
                    && (g as f64) * t.ds < 8.0 + c.speed * h * 3.0
                    && c.loc.d.abs() < lim + 25.0
                {
                    e.cov += g as f64;
                }
            } else {
                e.cov = if lap != 0 {
                    0.0
                } else {
                    e.cov + d.max(0) as f64
                };
            }
            let pr = e.raw * n + i;
            if e.max_p.is_none_or(|m| pr > m) {
                let a = e.max_p.unwrap_or(pr).div_euclid(24);
                let b = pr.div_euclid(24);
                if b > a && b >= 0 {
                    e.stamp.insert(b, self.race_t);
                }
                e.max_p = Some(pr);
            }
            e.prog = pr;
            if own
                && e.ap.is_none()
                && c.on_track.is_some_and(|x| x < 1)
                && c.speed > 10.0
                && c.loc.e > 0.3
            {
                e.valid = false;
            }
            let third = (i as f64 / n as f64 * 3.0).floor() as usize;
            if let Some(sec) = e.sec {
                if third == (sec + 1) % 3 {
                    let st = e.lap_t - e.sec_t;
                    if e.started {
                        e.sect[sec] = Some(st);
                        let best = e.best_sec[sec];
                        if best.is_none_or(|b| b == 0.0 || st < b) {
                            e.best_sec[sec] = Some(st);
                        }
                        if own {
                            let who = self.who(id);
                            self.emit_who(
                                who,
                                EventKind::Sector {
                                    n: sec as u32 + 1,
                                    time: st,
                                    best,
                                },
                            );
                        }
                    }
                    let e = &mut self.entries[k];
                    e.sec_t = if third == 0 { 0.0 } else { e.lap_t };
                }
            }
            let c = &self.cars[k];
            let e = &mut self.entries[k];
            e.sec = Some(third);
            if !(lap == 1 && e.raw * n > e.lap_mark.unwrap_or(0)) {
                continue;
            }
            e.lap_mark = Some(e.raw * n);
            let cut = if e.flew && e.started {
                e.cov / n as f64
            } else {
                1.0
            };
            e.cov = 0.0;
            e.flew = c.air != 0;
            if cut < 0.6 {
                e.lap_t = 0.0;
                e.sect = [None; 3];
                e.valid = true;
                if own {
                    self.msg("트랙을 많이 건너뛰어 이번 랩은 세지 않았어요");
                }
                continue;
            }
            if cut < 0.97 {
                e.valid = false;
            }
            let mut lap_event = None;
            if e.started {
                e.laps += 1;
                let time = e.lap_t;
                e.times.push(time);
                if e.valid && e.best_lap.is_none_or(|b| b == 0.0 || time < b) {
                    e.best_lap = Some(time);
                }
                if e.valid && self.best.is_none_or(|b| time < b.t) {
                    self.best = Some(Best { t: time, car: id });
                }
                if own {
                    lap_event = Some(EventKind::Lap {
                        car: id,
                        time,
                        valid: e.valid,
                        n: e.laps,
                        best: e.best_lap,
                        auto: e.auto_l,
                    });
                }
                e.auto_l = 0;
            }
            if let Some(ev) = lap_event {
                let who = self.who(id);
                self.emit_who(who, ev);
            }
            let e = &mut self.entries[k];
            e.started = true;
            e.lap_t = 0.0;
            e.valid = true;
            self.cars[k].lap_harv = 0.0;
            e.sect = [None; 3];
            if self.options.mode == GameMode::Race
                && e.finished == 0
                && (e.laps >= self.options.laps || self.done)
            {
                self.fin += 1;
                e.finished = self.fin;
                e.fin_t = Some(self.race_t);
                e.fin_cool = true;
                self.done = true;
                if own {
                    let pos = e.finished;
                    let who = self.who(id);
                    self.emit_who(who, EventKind::Finish { pos });
                }
            }
        }
        if self.tk % 12 == 0 {
            self.rank();
        }
        self.pit_service(h);
    }

    /// 피트에서 정비.
    fn pit_service(&mut self, h: f64) {
        let cur = if self.player().mode == PlayerMode::Drive {
            self.player().car
        } else {
            None
        };
        let other = self.players.get(1 - self.sw.min(1)).and_then(|p| p.car);
        for u in [cur, other].into_iter().flatten() {
            let Some(k) = self.index_of(u) else { continue };
            if self.cars[k].air != 0 {
                continue;
            }
            let second = self.players.len() > 1 && self.players[1 - self.sw].car == Some(u);
            let pi = if second { 1 - self.sw } else { self.sw };
            let c = &self.cars[k];
            let nt = match self.players[pi].pit_t {
                PitChoice::Keep => None,
                PitChoice::Same => Some(c.tyre),
                PitChoice::Tyre(t) => Some(t),
            };
            let hurt = c.damage > 0.02 || c.lost.contains(&true);
            self.entries[k].svc = 0.0;
            let wants =
                hurt || nt.is_some_and(|nt| nt != c.tyre || c.wh.iter().any(|w| w.wear > 0.02));
            if !(c.speed < 1.2 && self.in_pit(k) && !c.towed && wants) {
                self.entries[k].pit_t = 0.0;
                continue;
            }
            let svc = if nt.is_some() { 2.4 } else { 0.8 } + c.damage * 3.5;
            let e = &mut self.entries[k];
            e.pit_t += h;
            e.svc = svc;
            if e.pit_t <= svc {
                continue;
            }
            e.pit_t = 0.0;
            if hurt {
                self.cars[k].repair();
            }
            if let Some(nt) = nt {
                self.cars[k].set_tyre(nt);
                let prof = self.profile(k, nt);
                let slot = if self.player().car == Some(u) {
                    self.sw
                } else {
                    1 - self.sw
                };
                self.players[slot].prof = prof;
            }
            self.cars[k].soc = self.cars[k].spec.battery;
            let who = self.who(u);
            self.emit_who(
                who,
                EventKind::Pit {
                    car: u,
                    tyre: nt,
                    fix: hurt,
                },
            );
        }
    }

    /// 피트 차로 안쪽인지 (`inPit`).
    pub(crate) fn in_pit(&self, k: usize) -> bool {
        let t = &self.track;
        if t.roam {
            return false;
        }
        let c = &self.cars[k];
        let i = c.loc.i;
        let s = t.s_signed(i);
        let w = f64::from(if t.pit.side > 0.0 { t.wl[i] } else { t.wr[i] });
        s > t.pit.a && s < t.pit.b && c.loc.d * t.pit.side > w + t.pit.off0
    }

    /// 정비할 때 끼울 타이어를 바꾼다.
    pub fn cycle_tyre(&mut self) -> PitChoice {
        let p = self.pl();
        p.pit_t = p.pit_t.next();
        p.pit_t
    }

    /// 순위와 선두와의 차이.
    pub(crate) fn rank(&mut self) {
        if self.net.is_some() {
            self.net_finish_order();
        }
        let gone: &[(Car, Entry)] = self.net.as_ref().map_or(&[], |n| &n.gone);
        let entry = |id: usize| -> &Entry {
            match self.index_of(id) {
                Some(i) => &self.entries[i],
                None => &gone.iter().find(|g| g.0.id == id).expect("racer").1,
            }
        };
        let mut order = self.racers();
        order.sort_by(|&a, &b| {
            let (a, b) = (entry(a), entry(b));
            let fin = |e: &Entry| if e.finished != 0 { e.finished } else { 99 };
            a.out
                .cmp(&b.out)
                .then(fin(a).cmp(&fin(b)))
                .then(b.prog.cmp(&a.prog))
                .then(a.grid.unwrap_or(0).cmp(&b.grid.unwrap_or(0)))
        });
        // (차 id, 순위, 선두와의 차이)
        let mut out: Vec<(usize, u32, Option<f64>)> = Vec::with_capacity(order.len());
        if let Some(&lead) = order.first() {
            let l = entry(lead);
            for (pos, &id) in order.iter().enumerate() {
                let c = entry(id);
                let gap = if id == lead {
                    Some(0.0)
                } else {
                    let b = c.max_p.unwrap_or(0).div_euclid(24);
                    if c.finished != 0 && l.finished != 0 {
                        Some(c.fin_t.unwrap_or(f64::NAN) - l.fin_t.unwrap_or(f64::NAN))
                    } else {
                        match (l.stamp.get(&b), c.stamp.get(&b)) {
                            (Some(a), Some(m)) => Some(m - a),
                            _ => c.gap,
                        }
                    }
                };
                out.push((id, pos as u32 + 1, gap));
            }
        }
        for (id, pos, gap) in out {
            let e = match self.index_of(id) {
                Some(i) => &mut self.entries[i],
                None => {
                    let n = self.net.as_mut().expect("gone racer");
                    &mut n.gone.iter_mut().find(|g| g.0.id == id).expect("racer").1
                }
            };
            e.pos = pos;
            e.gap = gap;
        }
        self.order = order;
    }

    /// 트랙 위로 되돌린다 (`reset(c)`).
    pub fn reset(&mut self, id: usize) {
        if let Some(i) = self.index_of(id) {
            self.reset_at(i);
        }
    }

    pub(crate) fn reset_at(&mut self, i: usize) {
        if self.cars[i].towed || self.cars[i].wait_tow {
            return;
        }
        self.unhook(self.cars[i].id);
        if self.track.roam {
            self.put_on_road(i);
            return;
        }
        let t = self.track.clone();
        let c = &mut self.cars[i];
        let k = c.loc.i;
        c.dents.truncate(24);
        let line = crate::physics::m::or(f64::from(t.line[k]), 0.0);
        c.place(&*t, k as f64, max(-3.0, min(3.0, line)), 0.0);
        for w in &mut c.wh {
            w.om = 0.0;
        }
    }

    /// 순위표 이름: 빈 차에 남은 이름이 다른 차를 모는 사람과 겹치면 '빈 차'.
    pub fn label(&self, id: usize) -> String {
        let Some(i) = self.index_of(id) else {
            return String::new();
        };
        let name = |k: usize| -> &str {
            let e = &self.entries[k];
            e.pilot_now
                .as_ref()
                .or(e.pilot.as_ref())
                .map_or("", |p| &p.name)
        };
        let on = |k: usize| self.cars[k].driver != DriverKind::None || self.own(self.cars[k].id);
        let me = name(i);
        if !on(i)
            && self.entries[i].finished == 0
            && !me.is_empty()
            && (0..self.cars.len())
                .any(|q| q != i && self.entries[q].racer && on(q) && name(q) == me)
        {
            "빈 차".to_string()
        } else {
            me.to_string()
        }
    }

    /// 리타이어: 차를 세우고 선수가 내린다.
    pub(crate) fn retire_car(&mut self, i: usize) {
        self.entries[i].out = true;
        let c = &self.cars[i];
        let side = crate::physics::m::sign(c.loc.d) * -3.0;
        let from = [c.p[0] + c.r[0] * side, 0.0, c.p[2]];
        let d = self.door(i, Some(from));
        let y = self.cars[i].p[1];
        let id = self.entries[i]
            .pilot
            .clone()
            .unwrap_or_else(|| Pilot::new("", 0));
        let mut n = Person::new(id);
        self.put_person(&mut n, d[0], d[2], 0.0, y);
        n.ped.helmet = true;
        n.npc = Some(NpcState { t: 6.0 });
        self.npcs.push(n);
        self.cars[i].driver = DriverKind::None;
        self.entries[i].driver = None;
        let car = self.cars[i].id;
        self.emit(EventKind::Retire {
            car,
            npc: self.npcs.len() - 1,
        });
    }
}
