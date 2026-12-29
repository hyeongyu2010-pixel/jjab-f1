//! 도시의 보행자를 월드에 잇는다: 플레이어 둘레에만 두고, 차와 부딪히게 한다.

use super::*;
use crate::city::crowd::{Crowd, Threat};
use crate::city::roads::roads;

/// 이보다 멀어지면 다른 곳에 다시 나타난다.
const FAR: f64 = 165.0;
/// 새로 나타날 때 보여도 되는 거리.
const OPEN: f64 = 112.0;

impl World {
    pub(crate) fn start_crowd(&mut self) {
        let Some(city) = self.track.city.clone() else {
            return;
        };
        let count = match self.options.crowd {
            Density::Few => 45,
            Density::Normal => 90,
            Density::Many => 150,
        };
        let mut t = Crowd::new(&city, roads(), count);
        let eyes = self.eyes();
        let mut rng = self.rng;
        for k in 0..count {
            t.place(&city, k, &eyes, FAR - 25.0, &mut || rng.next_f64(), &|_| {
                true
            });
        }
        self.crowd = Some(Box::new(t));
    }

    pub(crate) fn crowd_tick(&mut self, h: f64) {
        let (Some(mut t), Some(city)) = (self.crowd.take(), self.track.city.clone()) else {
            return;
        };
        let eyes = self.eyes();
        let gap = |p: [f64; 3]| {
            eyes.iter()
                .map(|e| hypot(e[0] - p[0], e[2] - p[2]))
                .fold(f64::MAX, f64::min)
        };
        let mut threats: Vec<Threat> = Vec::new();
        for c in &self.cars {
            if c.air == 0 && c.p[1] > -400.0 && gap(c.p) < FAR + 30.0 {
                threats.push(Threat {
                    car: c.id,
                    p: c.p,
                    v: [c.v[0], c.v[2]],
                    f: [-c.r[2], -c.r[8]],
                    hl: c.d.hl,
                    hw: c.d.hw,
                    calm: c.kin,
                });
            }
        }
        let now = self.signal_time();
        let rng = &mut self.rng;
        t.step(&city, &threats, now, h, &mut || rng.next_f64());
        if self.tk % 4 == 0 {
            t.spread();
            self.refill(&mut t, &city, &eyes);
        }
        for &(_, car) in &t.struck {
            let Some(i) = self.index_of(car) else {
                continue;
            };
            let own = self.own(car);
            let c = &mut self.cars[i];
            let k = 1.0 - 60.0 / c.m;
            c.v[0] *= k;
            c.v[2] *= k;
            if own {
                self.emit(EventKind::Hit { v: 2.0 });
            }
        }
        // 사고 소리에 달아난다
        for i in 0..self.players.len() {
            let car = self.players[i].car.and_then(|id| self.car(id));
            if let Some(c) = car.filter(|c| c.hit > 2.5) {
                t.scare(c.p, 24.0);
            }
        }
        // 걷는 플레이어와는 서로 살짝 밀린다
        for p in &mut self.players {
            let Some(me) = p.ped.as_mut().filter(|_| p.mode == PlayerMode::Foot) else {
                continue;
            };
            for q in t.people.iter_mut().filter(|q| q.on) {
                let (dx, dz) = (q.p[0] - me.ped.p[0], q.p[2] - me.ped.p[2]);
                let d = hypot(dx, dz);
                if d > 0.62 || d < 1e-6 || (q.p[1] - me.ped.p[1]).abs() > 1.5 {
                    continue;
                }
                let k = (0.62 - d) / d;
                q.p[0] += dx * k * 0.3;
                q.p[2] += dz * k * 0.3;
                me.ped.p[0] -= dx * k * 0.1;
                me.ped.p[2] -= dz * k * 0.1;
            }
        }
        self.crowd = Some(t);
    }

    /// 멀리 떨어진 사람을 보이지 않는 곳에 다시 놓는다.
    fn refill(&mut self, t: &mut Crowd, city: &crate::city::City, eyes: &[[f64; 3]]) {
        let n = t.people.len();
        let mut budget = 2;
        for q in 0..n / 10 + 1 {
            let k = (self.tk as usize / 4 * (n / 10 + 1) + q) % n;
            let p = t.people[k];
            let far = eyes
                .iter()
                .map(|e| hypot(e[0] - p.p[0], e[2] - p.p[2]))
                .fold(f64::MAX, f64::min);
            // 가려진 먼 사람도 가까운 거리로 옮긴다
            let idle = far > 100.0
                && eyes
                    .iter()
                    .all(|e| !city.sees([e[0], e[1] + 2.4, e[2]], [p.p[0], p.p[1] + 1.0, p.p[2]]));
            if p.on && far < FAR && !idle || budget == 0 {
                continue;
            }
            budget -= 1;
            let mut rng = self.rng;
            let ok = |p: [f64; 3]| {
                eyes.iter().all(|e| {
                    let d = hypot(e[0] - p[0], e[2] - p[2]);
                    d > OPEN
                        || d > 40.0
                            && !city.sees([e[0], e[1] + 2.4, e[2]], [p[0], p[1] + 1.0, p[2]])
                }) && eyes
                    .iter()
                    .any(|e| hypot(e[0] - p[0], e[2] - p[2]) < FAR - 12.0)
            };
            if !t.place(city, k, eyes, FAR - 25.0, &mut || rng.next_f64(), &ok) {
                t.people[k].on = false;
                t.people[k].p[1] = -500.0;
            }
            self.rng = rng;
        }
    }
}
