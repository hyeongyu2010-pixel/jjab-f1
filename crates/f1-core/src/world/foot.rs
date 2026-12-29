//! 걷기, 타고 내리기, 차 세우기(히치), 차에서 쫓겨난 선수.

use std::f64::consts::PI;

use super::*;
use crate::jsmath::{atan2, max, min, or, sign, sin, smooth};
use crate::ped::{PedEvent, PedInput, PedState};

/// 각도를 `-π..π`로 (원본은 2π 대신 6.2832를 쓴다).
#[allow(clippy::approx_constant)]
fn wrap_angle(a: f64) -> f64 {
    ((a + PI) % 6.2832 + 6.2832) % 6.2832 - PI
}

fn set_emote(p: &mut Person, e: &str) {
    p.ped.emote.clear();
    p.ped.emote.push_str(e);
}

impl World {
    /// 차 `i`의 문 앞 위치와 쪽(+1 오른쪽, -1 왼쪽): `[x, y, z, side]`.
    pub fn door(&self, i: usize, from: Option<[f64; 3]>) -> [f64; 4] {
        let c = &self.cars[i];
        let r = c.r;
        let sd = from.map_or(-1.0, |f| {
            or(sign((f[0] - c.p[0]) * r[0] + (f[2] - c.p[2]) * r[6]), -1.0)
        });
        let x = c.d.door * sd;
        let z = c.d.seat[2];
        [
            c.p[0] + r[0] * x + r[2] * z,
            c.p[1],
            c.p[2] + r[6] * x + r[8] * z,
            sd,
        ]
    }

    pub(crate) fn put_person(&self, p: &mut Person, x: f64, z: f64, yaw: f64, y: f64) {
        p.ped
            .put(&(&*self.track, &*self.terrain), x, z, yaw, Some(y));
    }

    /// 걷는 사람 한 명을 움직이고 소리 사건을 옮긴다. `who`는 0이면 플레이어,
    /// `i + 1`이면 `npcs[i]`.
    fn step_person(&mut self, p: &mut Person, h: f64, inp: Option<&mut PedInput>, who: usize) {
        let mut ev = Vec::new();
        p.ped
            .step(h, &(&*self.track, &*self.terrain), &self.cars, inp, &mut ev);
        for e in ev {
            self.emit(match e {
                PedEvent::Bump { v } => EventKind::Bump { v },
                PedEvent::Step { k, walking } => EventKind::Step {
                    k,
                    ped: walking.then_some(who),
                },
                PedEvent::Jump => EventKind::Jump,
            });
        }
    }

    pub(crate) fn step_ped(&mut self, h: f64) {
        let s = self.sw;
        let Some(mut p) = self.players[s].ped.take() else {
            return;
        };
        let foot = self.players[s].mode == PlayerMode::Foot;
        let mut inp = self.players[s].input.ped();
        self.step_person(&mut p, h, foot.then_some(&mut inp), 0);
        if foot {
            self.players[s].input.jump = inp.jump;
        }
        self.players[s].ped = Some(p);
    }

    pub(crate) fn step_npcs(&mut self, h: f64) {
        if self.npcs.is_empty() {
            return;
        }
        let mut npcs = std::mem::take(&mut self.npcs);
        for (k, p) in npcs.iter_mut().enumerate() {
            self.npc(p, h, k);
        }
        self.npcs = npcs;
    }

    fn npc(&mut self, p: &mut Person, h: f64, k: usize) {
        let Some(n) = p.npc.as_mut() else { return };
        n.t += h;
        let t = n.t;
        let mut inp = PedInput::default();
        if p.ped.state == PedState::Ground {
            let pl = self.player();
            let u = match &pl.ped {
                Some(me) if pl.mode == PlayerMode::Foot => me.ped.p,
                _ => self.cur_car().map_or(p.ped.p, |i| self.cars[i].p),
            };
            if t < 6.0 {
                set_emote(p, "angry");
                let y = atan2(-(u[0] - p.ped.p[0]), -(u[2] - p.ped.p[2]));
                let d = wrap_angle(y - p.ped.yaw);
                p.ped.yaw += d * h * 4.0;
            } else {
                set_emote(p, "");
                let o = p.ped.go;
                let l = if o.d > 0.0 { 1.0 } else { -1.0 };
                let b = f64::from(if l > 0.0 {
                    self.track.bl[o.i]
                } else {
                    self.track.br[o.i]
                });
                if b - o.d.abs() > 1.1 {
                    inp.x = o.az * l;
                    inp.z = -o.ax * l;
                    inp.run = t < 9.0;
                } else if t > 14.0 {
                    set_emote(p, "cross");
                }
            }
        }
        self.step_person(p, h, Some(&mut inp), k + 1);
    }

    /// 걸어서 탈 수 있는 가장 가까운 차의 `id`.
    pub fn nearest(&self) -> Option<usize> {
        let p = self.player().ped.as_ref()?.ped.p;
        let mut best = None;
        let mut m = 4.6;
        for (i, c) in self.cars.iter().enumerate() {
            if c.air != 0 {
                continue;
            }
            let s = self.door(i, Some(p));
            let d = hypot(s[0] - p[0], s[2] - p[2]);
            if d < m && (c.p[1] - p[1]).abs() < 2.5 {
                m = d;
                best = Some(c.id);
            }
        }
        best
    }

    /// 차에서 내린다. `quick`이면 동작 없이 바로.
    pub fn exit(&mut self, quick: bool) -> bool {
        let Some(i) = self.cur_car() else {
            return false;
        };
        if self.player().mode != PlayerMode::Drive || self.phase != Phase::Race && !quick {
            return false;
        }
        if self.cars[i].air != 0 && !quick {
            self.msg("착륙한 뒤에 내릴 수 있어요");
            return false;
        }
        let t = self.track.clone();
        let mut d = self.door(i, None);
        let c = &self.cars[i];
        let mut o = Loc::default();
        t.locate(d[0], d[2], c.loc.i, &mut o);
        if o.d.abs() > f64::from(if o.d > 0.0 { t.bl[o.i] } else { t.br[o.i] }) - 0.6 {
            d = self.door(i, Some([2.0 * c.p[0] - d[0], 0.0, 2.0 * c.p[2] - d[2]]));
        }
        let c = &self.cars[i];
        let (cp, cr) = (c.p, c.r);
        let yaw = atan2(cr[2], cr[8]);
        let mut p = self
            .pl()
            .ped
            .take()
            .unwrap_or_else(|| Person::new(self.options.me.clone()));
        p.ped.side = [None; 3];
        self.put_person(
            &mut p,
            d[0],
            d[2],
            yaw + if d[3] < 0.0 { 1.57 } else { -1.57 },
            cp[1],
        );
        let id = self.cars[i].id;
        let pl = self.pl();
        pl.mode = PlayerMode::Foot;
        pl.car = None;
        self.last = Some(id);
        p.ped.car = None;
        if self.entries[i].ap.is_some() {
            self.entries[i].ap = None;
            self.cars[i].set_fsd(0, t.dirt);
        }
        let c = &self.cars[i];
        let sp = c.speed;
        p.ped.helmet = c.kind == VehicleId::F1 && !quick;
        let mut bail = false;
        if sp > 4.5 {
            self.entries[i].park_roll = true;
            p.ped.knock([
                c.v[0] * 0.9 + (d[0] - c.p[0]),
                2.0,
                c.v[2] * 0.9 + (d[2] - c.p[2]),
            ]);
            bail = true;
        } else if !quick {
            let a = [cp[0], cp[1] - 0.25, cp[2]];
            self.pl().tr = Some(Transition {
                kind: TransitionKind::Exit,
                t: 0.0,
                d: 0.95,
                car: id,
                a,
                b: p.ped.p,
                yaw: p.ped.yaw,
            });
            p.ped.state = PedState::Exit;
            p.ped.p = a;
        }
        self.pl().ped = Some(p);
        if bail {
            self.emit(EventKind::Bail);
        }
        self.emit(EventKind::Exit);
        true
    }

    /// 손을 든 사람들이 AI 차를 세운다. 가장 먼저 설 수 있는 차 한 대가 옆에 선다.
    pub(crate) fn hailing(&mut self, h: f64) {
        let s = self.sw;
        let foot = self.players[s].mode == PlayerMode::Foot;
        let tr = self.players[s].tr.is_some();
        if let Some(p) = self.players[s].ped.as_mut() {
            if p.hail > 0.0 {
                p.hail -= h;
            }
            let stop = foot && !tr && p.hail > 0.0;
            set_emote(p, if stop { "stop" } else { "" });
        }
        if let Some(mut p) = self.players[s].ped.take() {
            if foot && p.hail > 0.0 {
                let go = p.ped.go;
                self.hail_one(&go, &mut p.hail, &mut p.hc, h);
            }
            self.players[s].ped = Some(p);
        }
        if self.net.is_some() {
            self.net_hailing(h);
        }
        for (c, e) in self.cars.iter().zip(&mut self.entries) {
            if e.halt != 0 {
                e.halt -= 1;
                if e.halt == 0 && c.driver == DriverKind::Ai {
                    if let Some(d) = e.driver.as_mut() {
                        d.limit = 1e9;
                    }
                }
            }
        }
    }

    pub(crate) fn hail_one(&mut self, go: &Loc, hail: &mut f64, st: &mut HailState, h: f64) {
        let t = self.track.clone();
        let n = t.n as f64;
        let gap = |c: &Car| {
            let mut d = go.i as f64 - c.loc.i as f64;
            if d > n / 2.0 {
                d -= n;
            }
            if d < -n / 2.0 {
                d += n;
            }
            d * t.ds
        };
        let brake = |c: &Car| {
            if c.kind == VehicleId::F1 {
                17.0 * 0.56
            } else {
                (7.6 + 6.0 * max(0.0, or(c.spec.grip, 1.0) - 0.7) / 0.3) * 0.56
            }
        };
        let time = self.time;
        let ok = |c: &Car, e: &Entry| {
            c.driver == DriverKind::Ai
                && e.driver.is_some()
                && !c.far
                && e.ret == 0.0
                && e.finished == 0
                && !c.towed
                && !e.no_hail.is_some_and(|x| x > time)
        };
        let mut k = st.car.and_then(|id| self.index_of(id));
        if let Some(i) = k {
            if !ok(&self.cars[i], &self.entries[i]) || gap(&self.cars[i]) < -8.0 {
                k = None;
                st.car = None;
            }
        }
        if k.is_none() {
            let mut m = 420.0;
            for (i, c) in self.cars.iter().enumerate() {
                if !ok(c, &self.entries[i]) {
                    continue;
                }
                let g = gap(c);
                if g < m && g > c.speed * c.speed / (2.0 * brake(c)) + 3.0 + c.speed * 0.15 {
                    m = g;
                    k = Some(i);
                }
            }
            st.car = k.map(|i| self.cars[i].id);
            st.t = 0.0;
            st.side = 0.0;
        }
        let Some(i) = k else { return };
        self.entries[i].halt = 3;
        // 사람 옆 2.3m로 붙어 선다. 가장자리면 안쪽, 한복판이면 차가 있는 쪽
        let c = &self.cars[i];
        let d = go.d;
        let gk = go.i;
        let l = if d > 0.0 { 1.0 } else { -1.0 };
        let w = f64::from(if l > 0.0 { t.wl[gk] } else { t.wr[gk] });
        let g = gap(c);
        let edge = d.abs() > w - 3.4;
        if st.side == 0.0 || g > 130.0 {
            st.side = if edge {
                -l
            } else if c.loc.d + (f64::from(t.line[gk]) - f64::from(t.line[c.loc.i])) > d {
                1.0
            } else {
                -1.0
            };
        }
        let q = d + st.side * 2.35;
        let halt_d =
            (g < 130.0).then(|| clamp(q, -f64::from(t.wr[gk]) + 1.05, f64::from(t.wl[gk]) - 1.05));
        let near = (go.d - c.loc.d).abs() < c.d.hw + 0.8;
        let limit = (2.0 * brake(c) * max(0.0, g - if near { c.d.hl + 1.7 } else { 1.0 })).sqrt();
        let speed = c.speed;
        let e = &mut self.entries[i];
        e.halt_d = halt_d;
        if let Some(drv) = e.driver.as_mut() {
            drv.limit = limit;
            drv.stuck = 0.0;
            drv.jam = 0.0;
        }
        if *hail > 0.0 {
            *hail = max(*hail, 0.5);
        }
        if speed < 1.5 {
            st.t += h;
            if st.t > 8.0 {
                e.no_hail = Some(time + 20.0);
                st.car = None;
                if *hail != 0.0 {
                    *hail = 0.0;
                }
            }
        }
    }

    /// 걷는 중에 차에 탄다. `to`가 없으면 가장 가까운 차. 없거나 달리는 중이면
    /// 손을 들어 차를 세운다.
    pub fn enter(&mut self, to: Option<usize>) -> bool {
        let s = self.sw;
        if self.lift.is_some_and(|l| l.who == s)
            || to.is_none() && (self.at_vault(s) || self.ride())
        {
            return true;
        }
        let pl = &self.players[s];
        if pl.mode != PlayerMode::Foot
            || !pl
                .ped
                .as_ref()
                .is_some_and(|p| matches!(p.ped.state, PedState::Ground | PedState::Air))
        {
            return false;
        }
        let target = to
            .or_else(|| self.nearest())
            .and_then(|id| self.index_of(id));
        // 온라인: 남이 모는 견인차에는 못 탄다
        let theirs = |i: usize| {
            self.net.is_some() && self.cars[i].far && self.cars[i].kind == VehicleId::Tow
        };
        if target.is_some_and(theirs) {
            return false;
        }
        let ai = self
            .cars
            .iter()
            .zip(&self.entries)
            .any(|(c, e)| c.driver == DriverKind::Ai && !e.out);
        let i = match target {
            Some(i) if self.cars[i].speed <= 12.0 => i,
            _ => {
                let human = target.is_some_and(|i| self.cars[i].driver == DriverKind::Human);
                if ai && !human {
                    let p = self.players[s].ped.as_mut().expect("on foot");
                    let first = !(p.hail > 0.0);
                    p.hail = 7.0;
                    if first {
                        self.msg("손을 들어 차를 세웁니다");
                    }
                } else if target.is_some() {
                    self.msg("차가 너무 빨라요. 앞을 막아 세워 보세요");
                }
                return false;
            }
        };
        let t = self.track.clone();
        let id = self.cars[i].id;
        {
            let p = self.players[s].ped.as_mut().expect("on foot");
            p.hail = 0.0;
            p.hc.car = None;
        }
        if self.entries[i].ap.is_some() {
            self.entries[i].ap = None;
            self.cars[i].set_fsd(0, t.dirt);
        }
        // 2인 모드: 2P는 1P가 두고 온 차로 옮겨 탄다
        if self.players.len() > 1 && self.players[1 - s].car == Some(id) {
            let free = |k: usize| {
                k != i
                    && self.cars[k].driver == DriverKind::None
                    && !self.cars[k].kin
                    && !self.cars[k].towed
            };
            let o = self
                .last
                .and_then(|x| self.index_of(x))
                .filter(|&k| free(k))
                .or_else(|| (0..self.cars.len()).find(|&k| free(k)));
            let Some(o) = o else { return false };
            let oid = self.cars[o].id;
            self.players[1 - s].car = Some(oid);
            if self.entries[o].racer {
                self.players[1 - s].me = oid;
            }
            self.entries[o].pilot_now = self.options.p2.as_ref().map(|p| p.me.clone());
            self.cars[o].parked = false;
            self.entries[o].out = false;
            self.entries[o].park_roll = false;
            self.entries[o].assist_set = true;
            let prof = self.profile(o, self.cars[o].tyre);
            self.players[1 - s].prof = prof;
            if self.last == Some(oid) {
                self.last = None;
            }
            self.emit(EventKind::Trade {
                car: id,
                other: oid,
            });
        }
        let mut p = self.players[s].ped.take().expect("on foot");
        if self.cars[i].driver == DriverKind::Human {
            let e = &self.entries[i];
            let victim = e
                .pilot_now
                .as_ref()
                .or(e.home.as_ref())
                .map(|p| p.name.clone());
            self.cars[i].driver = DriverKind::None;
            // 온라인: 상대는 자기 화면에서 스스로 굴러 나온다
            self.emit(EventKind::Steal {
                car: id,
                npc: None,
                victim,
            });
        } else if self.cars[i].driver != DriverKind::None {
            // 상대 선수를 내리게 하고 탑승
            let c = &self.cars[i];
            let (cp, pp) = (c.p, p.ped.p);
            let d = self.door(i, Some([2.0 * cp[0] - pp[0], 0.0, 2.0 * cp[2] - pp[2]]));
            let pilot = self.entries[i]
                .pilot
                .clone()
                .unwrap_or_else(|| Pilot::new("", 0));
            let mut n = Person::new(pilot);
            self.put_person(
                &mut n,
                d[0],
                d[2],
                atan2(-(pp[0] - d[0]), -(pp[2] - d[2])),
                cp[1],
            );
            n.ped.helmet = self.traffic.is_none();
            n.npc = Some(NpcState { t: 0.0 });
            n.ped
                .knock([(d[0] - cp[0]) * 1.4, 1.6, (d[2] - cp[2]) * 1.4]);
            self.npcs.push(n);
            self.cars[i].driver = DriverKind::None;
            self.entries[i].driver = None;
            self.emit(EventKind::Steal {
                car: id,
                npc: Some(self.npcs.len() - 1),
                victim: None,
            });
        }
        self.entries[i].park_roll = false;
        self.cars[i].brk = 1.0;
        let d = self.door(i, Some(p.ped.p));
        p.ped.state = PedState::Enter;
        self.players[s].tr = Some(Transition {
            kind: TransitionKind::Enter,
            t: 0.0,
            d: 0.95,
            car: id,
            a: p.ped.p,
            b: [d[0], d[1], d[2]],
            yaw: p.ped.yaw,
        });
        self.players[s].ped = Some(p);
        if self.net.is_some() {
            self.net_claim(i);
            if let Some(n) = self.net.as_mut() {
                n.robbed = None;
            }
        }
        true
    }

    /// 타고 내리는 동작.
    #[allow(clippy::approx_constant)] // 원본은 3.14를 쓴다
    pub(crate) fn trans(&mut self, h: f64) {
        let s = self.sw;
        let Some(mut r) = self.players[s].tr else {
            return;
        };
        let Some(i) = self.index_of(r.car) else {
            self.players[s].tr = None;
            return;
        };
        let Some(mut p) = self.players[s].ped.take() else {
            return;
        };
        r.t += h / r.d;
        let c = &self.cars[i];
        let rm = c.r;
        let st = c.d.seat;
        let seat = [
            c.p[0] + rm[0] * st[0] + rm[2] * st[2],
            c.p[1] - 0.3 + st[1],
            c.p[2] + rm[6] * st[0] + rm[8] * st[2],
        ];
        let t = min(1.0, r.t);
        let mut entered = false;
        let mut left = false;
        match r.kind {
            TransitionKind::Enter => {
                let a = smooth(0.0, 0.32, t);
                let b = smooth(0.32, 1.0, t);
                let door = self.door(i, Some(r.a));
                for k in 0..3 {
                    let m = r.a[k] + (door[k] - r.a[k]) * a;
                    p.ped.p[k] = m + (seat[k] - m) * b;
                }
                p.ped.p[1] = r.a[1] + (seat[1] - r.a[1]) * b + sin(b * 3.14) * 0.52;
                let d = wrap_angle(atan2(rm[2], rm[8]) - p.ped.yaw);
                p.ped.yaw += d * min(1.0, h * 7.0);
                p.sit = b;
                entered = t >= 1.0;
            }
            TransitionKind::Exit => {
                let b = smooth(0.0, 0.8, t);
                for k in 0..3 {
                    p.ped.p[k] = seat[k] + (r.b[k] - seat[k]) * b;
                }
                p.ped.p[1] += sin(b * 3.14) * 0.52;
                p.sit = 1.0 - b;
                left = t >= 1.0;
            }
        }
        self.players[s].tr = Some(r);
        if entered {
            self.players[s].mode = PlayerMode::Drive;
            self.players[s].car = Some(r.car);
            self.cars[i].parked = false;
            self.entries[i].out = false;
            self.entries[i].pilot_now = Some(self.options.me.clone());
            if self.entries[i].racer {
                self.players[s].me = r.car;
            }
            p.ped.state = PedState::Seat;
            p.sit = 1.0;
            self.players[s].tr = None;
            self.players[s].us = 0.0;
            self.players[s].prof = self.profile(i, self.cars[i].tyre);
            self.players[s].input.jump = false;
        } else if left {
            p.ped.state = PedState::Ground;
            p.sit = 0.0;
            self.players[s].tr = None;
        }
        p.ped.sit = p.sit > 0.5;
        self.players[s].ped = Some(p);
        if entered {
            self.emit(EventKind::Enter { car: r.car });
            self.took(r.car);
        }
    }
}
