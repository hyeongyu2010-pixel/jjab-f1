//! 자율주행: 단계 전환, 목적지, 운전.

use super::*;
use crate::jsmath::{max, min, or};
use crate::vehicles::{fsd_spec, fsd_use, FSD};

impl World {
    /// 채팅 명령. `level`: 1(가장 빠름)..5(가장 느림), 0 끄기. 1P가 다른 차에 있으면
    /// 2P 차에 적용한다.
    pub fn fsd_cmd(&mut self, level: usize) -> bool {
        let a = (self.player().mode == PlayerMode::Drive)
            .then(|| self.cur_car())
            .flatten();
        let c = a.or_else(|| self.other_car());
        c.is_some_and(|i| self.fsd_set(i, level))
    }

    /// 다른 플레이어의 차 (`this.p2._car`).
    fn other_car(&self) -> Option<usize> {
        if self.players.len() < 2 {
            return None;
        }
        self.players[1 - self.sw]
            .car
            .and_then(|id| self.index_of(id))
    }

    /// 그 차의 지금 자율주행 단계 (바꾸는 중이면 목표 단계).
    pub fn fsd_now(&self, id: usize) -> usize {
        self.entry(id)
            .and_then(|e| e.ap.as_ref())
            .map_or(0, |a| a.to.filter(|&t| t != 0).unwrap_or(a.level))
    }

    fn fsd_prof(&self, i: usize, level: usize) -> Vec<f32> {
        let c = &self.cars[i];
        let b = c.stock();
        let mut spec = b;
        spec.apply(&fsd_spec(level, &b, c.d, self.track.dirt));
        lap_sim(
            &self.track,
            &spec,
            c.tyre,
            fsd_use(level, &b) * 0.955,
            &self.ctx.grip,
        )
        .v
    }

    fn fsd_say(&mut self, i: usize, notice: FsdNotice, level: Option<usize>) {
        let who = self.who(self.cars[i].id);
        self.emit_who(who, EventKind::Fsd { notice, level });
    }

    pub(crate) fn fsd_set(&mut self, i: usize, level: usize) -> bool {
        let t = self.track.clone();
        let has = self.entries[i].ap.is_some();
        if t.roam {
            self.msg("시내에서는 자율주행을 쓸 수 없어요");
            return false;
        }
        let c = &mut self.cars[i];
        if level == 1 && !has && c.dead && !c.towed && !c.kin && !c.far {
            c.repair();
            c.wait_tow = false;
        }
        if c.air != 0 {
            self.msg("착륙한 뒤에 켤 수 있어요");
            return false;
        }
        if c.dead || c.towed || c.wait_tow || c.kin || c.far {
            self.msg("고장 난 차는 자율주행을 켤 수 없어요");
            return false;
        }
        if level == 0 && !has {
            self.msg("자율주행이 꺼져 있어요");
            return true;
        }
        if level != 0 {
            self.fsd_last = level;
        }
        if !has {
            // 지금 자리와 속도에서 부드럽게 이어받는다
            let opts = DriverOpts {
                skill: Some(1.0),
                ..DriverOpts::default()
            };
            let mut d = Driver::new(&self.cars[i], &t, opts, &self.ctx.grip);
            let c = &self.cars[i];
            d.off = c.loc.d - f64::from(t.line[c.loc.i]);
            d.prof = self.fsd_prof(i, level);
            let c = &mut self.cars[i];
            c.set_fsd(level, t.dirt);
            c.dz = 0.0;
            c.d_b = 0.0;
            c.nitro = 0.0;
            if c.gear < 1 {
                c.gear = 1;
            }
            let ty = c.tyre;
            let prof: Arc<[f32]> = Arc::from(d.prof.as_slice());
            let e = &mut self.entries[i];
            e.ds = None;
            e.ap = Some(Autopilot {
                level,
                driver: d,
                ty,
                to: None,
                b: 0.0,
                s: 0.0,
                lim: 0.0,
                np: None,
                dest: None,
                arr: false,
                g0: None,
                pi: None,
                bad: 0.0,
                off: None,
                ot: 0.0,
                fl: None,
            });
            self.fsd_line(i, prof);
            self.fsd_say(i, FsdNotice::On, Some(level));
            return true;
        }
        let a = self.entries[i].ap.as_mut().expect("autopilot");
        if level == a.level {
            if a.to.is_some() {
                a.to = None;
                a.driver.limit = 1e9;
            }
            self.fsd_say(i, FsdNotice::On, Some(level));
            return true;
        }
        if level != 0 && a.to == Some(level) {
            return true;
        }
        if level != 0 && level < a.level {
            a.to = None;
            a.level = level;
            a.driver.limit = 1e9;
            let p = self.fsd_prof(i, level);
            let prof: Arc<[f32]> = Arc::from(p.as_slice());
            self.entries[i].ap.as_mut().expect("autopilot").driver.prof = p;
            self.cars[i].set_fsd(level, t.dirt);
            self.fsd_line(i, prof);
            self.fsd_say(i, FsdNotice::On, Some(level));
            return true;
        }
        if level == 0 && self.cars[i].hold {
            self.fsd_drop(i);
            self.fsd_say(i, FsdNotice::Off, None);
            return true;
        }
        // 느린 단계나 해제: 지금 성능으로 먼저 감속한 뒤 넘긴다
        let np: Arc<[f32]> = Arc::from(self.fsd_prof(i, level));
        let lim = max(self.cars[i].speed, 12.0);
        let a = self.entries[i].ap.as_mut().expect("autopilot");
        a.to = Some(level);
        a.np = Some(np);
        a.s = 0.0;
        a.lim = lim;
        let notice = if level != 0 {
            FsdNotice::Slow
        } else {
            FsdNotice::End
        };
        self.fsd_say(i, notice, Some(level));
        true
    }

    /// 자율주행 차의 프로파일을 그 차를 모는 플레이어에게 반영한다.
    fn fsd_line(&mut self, i: usize, prof: Arc<[f32]>) {
        if self.player().car == Some(self.cars[i].id) {
            self.pl().prof = prof;
        } else if self.players.len() > 1 {
            self.players[1 - self.sw].prof = prof;
        }
    }

    pub(crate) fn fsd_drop(&mut self, i: usize) {
        let was = self.entries[i].ap.take().is_some();
        let c = &mut self.cars[i];
        c.set_fsd(0, self.track.dirt);
        c.boost = false;
        if was {
            let prof = self.profile(i, self.cars[i].tyre);
            self.fsd_line(i, prof);
        }
    }

    /// 자율주행 한 틱 (`autoDrive`).
    pub(crate) fn auto_drive(&mut self, i: usize, h: f64) {
        let inp = self.player().input;
        let tyre = self.cars[i].tyre;
        let (level, to, stale) = {
            let a = self.entries[i].ap.as_ref().expect("autopilot");
            (a.level, a.to, a.ty != tyre)
        };
        if stale {
            let p = self.fsd_prof(i, level);
            let np = to.map(|to| Arc::<[f32]>::from(self.fsd_prof(i, to)));
            let prof: Arc<[f32]> = Arc::from(p.as_slice());
            let a = self.entries[i].ap.as_mut().expect("autopilot");
            a.ty = tyre;
            a.driver.prof = p;
            if np.is_some() {
                a.np = np;
            }
            self.fsd_line(i, prof);
        }
        let hold = self.cars[i].hold;
        let a = self.entries[i].ap.as_mut().expect("autopilot");
        a.b = if inp.brk > 0.5 && !hold { a.b + h } else { 0.0 };
        if a.b > 0.15 && a.to != Some(0) {
            self.fsd_set(i, 0);
        }
        let Some(mut a) = self.entries[i].ap.take() else {
            return;
        };
        let keep = self.auto_step(i, &mut a, h);
        self.entries[i].ap = Some(a);
        if !keep {
            // 감속을 마치고 해제
            self.fsd_drop(i);
            self.fsd_say(i, FsdNotice::Off, None);
        }
    }

    /// `false`면 자율주행을 끈다.
    fn auto_step(&mut self, i: usize, a: &mut Autopilot, h: f64) -> bool {
        let t = self.track.clone();
        let c = &mut self.cars[i];
        c.tc_on = true;
        c.abs_on = true;
        c.auto = true;
        c.esc_on = true;
        c.boost = false;
        c.shifted = 0;
        self.entries[i].auto_l = a.level;
        self.entries[i].valid = true;
        let mut lim = 1e9;
        if a.dest.is_some() && self.fsd_dest(i, a) {
            return true;
        }
        let c = &self.cars[i];
        if self.entries[i].finished != 0 {
            let fl = max(45.0, a.fl.unwrap_or_else(|| max(45.0, c.speed)) - 18.0 * h);
            a.fl = Some(fl);
            lim = fl;
        }
        let k = c.loc.i;
        if let Some(to) = a.to {
            let p = f64::from(a.np.as_ref().expect("next profile")[k]);
            a.lim = max(12.0, a.lim - 32.0 * h);
            lim = min(lim, max(p * 0.97, a.lim));
            a.s = if c.speed <= p * 1.04 + 1.0 && a.lim <= p {
                a.s + h
            } else {
                0.0
            };
            if a.s > 0.12 {
                if to == 0 {
                    return false;
                }
                a.level = to;
                a.to = None;
                let np = a.np.clone().expect("next profile");
                a.driver.prof = np.to_vec();
                self.cars[i].set_fsd(to, t.dirt);
                self.fsd_line(i, np);
                self.fsd_say(i, FsdNotice::On, Some(to));
                lim = if self.entries[i].finished != 0 {
                    a.fl.unwrap_or(f64::NAN)
                } else {
                    1e9
                };
            }
        }
        // 피트에서는 차로를 따라 나가고, 풀밭이나 비스듬히 선 자리에서는 천천히 길로
        // 돌아온 뒤 속도를 낸다
        {
            let c = &self.cars[i];
            let p = t.pit;
            let k = c.loc.i;
            let d = c.loc.d;
            let w = f64::from(if d > 0.0 { t.wl[k] } else { t.wr[k] });
            let out = d.abs() - w;
            let s = t.s_signed(k);
            let al = -(c.r[2] * f64::from(t.tx[k]) + c.r[8] * f64::from(t.tz[k]));
            let pit = s > p.a - 12.0 && s < p.b + 7.0 && d * p.side > 0.0 && out > p.off0 - 0.6;
            let (hold, speed) = (c.hold, c.speed);
            if out > 0.0 {
                a.driver.ext = max(a.driver.ext, out + 1.3);
            }
            a.ot = if out > 0.6 && !pit && a.dest.is_none() && !hold {
                a.ot + h
            } else {
                0.0
            };
            if a.ot > 6.0 {
                a.ot = 0.0;
                self.reset_at(i);
                let c = &self.cars[i];
                a.driver.off = c.loc.d - f64::from(t.line[c.loc.i]);
            }
            if pit {
                self.entries[i].halt = 2;
                self.entries[i].halt_d = Some(p.side * (w + 8.0));
                a.driver.ext = max(a.driver.ext, 12.0);
                lim = min(lim, 15.0);
            } else if out > 2.5 || out > 0.2 && speed < 25.0 {
                let off = max(17.0, a.off.unwrap_or(speed) - 24.0 * h);
                a.off = Some(off);
                lim = min(lim, off);
            } else {
                a.off = None;
            }
            if al < 0.85 {
                lim = min(lim, 8.0);
            }
        }
        if let Some(dest) = a.dest {
            let g = self.fsd_left(i, &dest);
            let c = &self.cars[i];
            let v = c.speed;
            let w = f64::from(if dest.d > 0.0 {
                t.wl[dest.i]
            } else {
                t.wr[dest.i]
            });
            let brake = FSD[a.level].boost.map_or(f64::NAN, |f| f.b);
            lim = min(lim, (2.0 * 0.5 * brake * max(0.0, g - 0.4)).sqrt() + 0.35);
            if g < 45.0 + v * 0.9 + (dest.d - c.loc.d).abs() * 6.0 {
                self.entries[i].halt = 2;
                self.entries[i].halt_d = Some(dest.d);
                a.driver.ext = max(a.driver.ext, dest.d.abs() - w + 1.4);
            }
        }
        // 1단계는 피하지 않고 밀고 간다
        let peds_only = a.level == 1;
        let c = &self.cars[i];
        let n = t.n as f64;
        if c.hold
            || lim < 2.0
            || a.pi.is_none_or(|pi| {
                (((c.loc.i as f64 - pi as f64 + n * 1.5) % n) - n / 2.0).abs() * t.ds > 14.0
            })
        {
            a.pi = Some(c.loc.i);
            a.bad = 0.0;
        }
        a.bad = or(a.bad, 0.0) + h * if c.r[4] < 0.35 { 3.0 } else { 1.0 };
        // 뒤집히거나 걸리면 스스로 복귀
        if a.bad > 3.4 {
            a.pi = None;
            a.bad = 0.0;
            self.reset_at(i);
            let c = &self.cars[i];
            a.driver.off = c.loc.d - f64::from(t.line[c.loc.i]);
        }
        a.driver.limit = lim;
        self.run_driver(i, &mut a.driver, h, peds_only);
        if self.cars[i].hold {
            self.cars[i].thr = 0.6;
        }
        if a.driver.stuck > 3.2 {
            self.reset_at(i);
            a.driver.stuck = 0.0;
            a.driver.tried = 0;
            let c = &self.cars[i];
            a.driver.off = c.loc.d - f64::from(t.line[c.loc.i]);
        }
        let p = self.pl();
        p.us = 0.0;
        p.rev_t = 0.0;
        true
    }

    /// 자율주행 중인 플레이어 차의 `id` (`fsdCar`).
    pub fn fsd_car(&self) -> Option<usize> {
        let a = (self.player().mode == PlayerMode::Drive)
            .then(|| self.cur_car())
            .flatten();
        [a, self.other_car()]
            .into_iter()
            .flatten()
            .find(|&i| self.entries[i].ap.is_some())
            .map(|i| self.cars[i].id)
    }

    /// 지도에 찍은 목적지로 간다. 트랙 밖을 찍으면 가장 가까운 곳까지 간다.
    pub fn fsd_go(&mut self, x: f64, z: f64) -> bool {
        if self.track.roam {
            self.guide_to(x, z);
            return true;
        }
        let Some(k) = self.fsd_car().and_then(|id| self.index_of(id)) else {
            return false;
        };
        let t = self.track.clone();
        let mut o = Loc::default();
        t.locate(x, z, t.nearest_index(x, z), &mut o);
        let hw = self.cars[k].d.hw;
        let d = clamp(
            o.d,
            -f64::from(t.br[o.i]) + 1.5 + hw * 0.4,
            f64::from(t.bl[o.i]) - 1.5 - hw * 0.4,
        );
        let p = t.at(o.i as f64 + o.f, d);
        let a = self.entries[k].ap.as_mut().expect("autopilot");
        a.dest = Some(Destination {
            i: o.i,
            f: o.f,
            d,
            x: p.x,
            y: p.y,
            z: p.z,
        });
        a.arr = false;
        a.g0 = None;
        a.to = None;
        self.fsd_say(k, FsdNotice::Go, None);
        true
    }

    /// 목적지까지 남은 거리 (m).
    fn fsd_left(&self, i: usize, d: &Destination) -> f64 {
        let c = &self.cars[i];
        let n = self.track.n as f64;
        let g = d.i as f64 + d.f - c.loc.i as f64 - or(c.loc.f, 0.0);
        ((g % n) + n) % n * self.track.ds
    }

    /// 도착했으면 세워 두고 `true`.
    fn fsd_dest(&mut self, i: usize, a: &mut Autopilot) -> bool {
        let dest = a.dest.expect("destination");
        let g = self.fsd_left(i, &dest);
        let thr = self.player().input.thr;
        let speed = self.cars[i].speed;
        if !a.arr
            && (g < 0.9 && speed < 1.2
                || a.g0.is_some_and(|g0| g0 < 40.0) && g > self.track.len * 0.5)
        {
            a.arr = true;
            self.fsd_say(i, FsdNotice::Arrive, None);
        }
        a.g0 = Some(g);
        if !a.arr {
            return false;
        }
        if thr > 0.4 {
            a.dest = None;
            a.arr = false;
            return false;
        }
        let c = &mut self.cars[i];
        c.thr = 0.0;
        c.brk = 1.0;
        c.steer *= 0.96;
        a.driver.stuck = 0.0;
        a.driver.off = c.loc.d - f64::from(self.track.line[c.loc.i]);
        if c.gear < 1 {
            c.gear = 1;
        }
        true
    }
}
