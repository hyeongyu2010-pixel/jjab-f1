//! 길가에 세워 둔 차. 멀리서는 그림뿐이고, 플레이어가 다가가면 진짜 차로 바뀌어
//! 부딪히거나 탈 수 있다.

use super::*;
use crate::city::kerb::{kerb, Kerb, Slot, CIVIL};

/// 종류마다 준비해 두는 차.
const POOL: usize = 4;
/// 진짜 차로 바꾸는 거리와 되돌리는 거리.
const NEAR: f64 = 38.0;
const AWAY: f64 = 56.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Spot {
    /// 그림.
    Still,
    /// 이 번호의 차가 서 있다.
    Real,
    /// 떠났거나 밀려났다.
    Empty,
}

#[derive(Debug, Clone)]
pub struct Parked {
    kerb: Arc<Kerb>,
    spots: Vec<Spot>,
    /// 차의 `id`와 지금 맡은 자리. [`CIVIL`] 순서로 [`POOL`]대씩.
    cars: Vec<(usize, Option<usize>)>,
}

impl Parked {
    /// 그림으로 그릴 자리.
    pub fn still(&self) -> impl Iterator<Item = (usize, &Slot)> {
        let still = |(k, _): &(usize, &Slot)| self.spots[*k] == Spot::Still;
        self.kerb.slots.iter().enumerate().filter(still)
    }
}

impl World {
    pub(crate) fn start_parked(&mut self) {
        let kerb = kerb();
        let mut cars = Vec::new();
        for (kind, paint) in &CIVIL {
            for _ in 0..POOL {
                let i = self.add_car(SpecPatch::EMPTY, TyreId::Medium, *kind, None);
                self.entries[i].livery = Some(paint.map(String::from));
                self.entries[i].badge = Badge::Civil;
                cars.push((self.cars[i].id, None));
                self.stow(i);
            }
        }
        self.parked = Some(Box::new(Parked {
            spots: vec![Spot::Still; kerb.slots.len()],
            kerb,
            cars,
        }));
        self.parked_tick();
    }

    /// 쓰지 않는 차를 보이지 않는 곳에 둔다.
    pub(super) fn stow(&mut self, i: usize) {
        let c = &mut self.cars[i];
        c.repair();
        c.driver = DriverKind::None;
        c.parked = true;
        c.kin = true;
        c.asleep = true;
        c.p = [i as f64 * 8.0, -500.0, 0.0];
        c.v = [0.0; 3];
        c.w = [0.0; 3];
        c.speed = 0.0;
    }

    pub(crate) fn parked_tick(&mut self) {
        let Some(mut t) = self.parked.take() else {
            return;
        };
        // 지금 자리와 곧 닿을 자리
        let mut eyes = self.eyes();
        for p in &self.players {
            if let Some(c) = p.car.and_then(|c| self.car(c)) {
                eyes.push(std::array::from_fn(|k| c.p[k] + c.v[k] * 0.7));
            }
        }
        let far = |p: [f64; 3]| {
            eyes.iter()
                .map(|e| hypot(e[0] - p[0], e[2] - p[2]))
                .fold(f64::MAX, f64::min)
        };
        let mut idle = vec![Vec::new(); CIVIL.len()];
        for k in 0..t.cars.len() {
            let (id, slot) = t.cars[k];
            let Some(i) = self.index_of(id) else { continue };
            let c = &self.cars[i];
            let held = self.own(id)
                || self.last == Some(id)
                || c.driver != DriverKind::None
                || c.rope.is_some()
                || c.hook_r.is_some()
                || c.towed
                || c.wait_tow;
            if let Some(s) = slot {
                let at = t.kerb.slots[s].p;
                let moved = hypot(c.p[0] - at[0], c.p[2] - at[2]) > 0.5 || c.damage > 0.02;
                if held || moved {
                    t.spots[s] = Spot::Empty;
                    t.cars[k].1 = None;
                } else if far(at) > AWAY {
                    t.spots[s] = Spot::Still;
                    t.cars[k].1 = None;
                    self.stow(i);
                    idle[k / POOL].push(k);
                }
            } else if !held && (c.p[1] < -400.0 || far(c.p) > 130.0) {
                self.stow(i);
                idle[k / POOL].push(k);
            }
        }
        let mut near: Vec<(f64, usize)> = Vec::new();
        for (s, slot) in t.kerb.slots.iter().enumerate() {
            let d = far(slot.p);
            match t.spots[s] {
                Spot::Still if d < NEAR => near.push((d, s)),
                Spot::Empty if d > 280.0 => t.spots[s] = Spot::Still,
                _ => {}
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, s) in near {
            let slot = t.kerb.slots[s];
            let Some(k) = idle[slot.look].pop() else {
                continue;
            };
            // 이미 다른 차가 서 있는 자리는 빈 자리로 친다
            let taken = self.cars.iter().any(|c| {
                (c.p[1] - slot.p[1]).abs() < 3.0
                    && hypot(c.p[0] - slot.p[0], c.p[2] - slot.p[2]) < 3.6
            });
            if taken {
                t.spots[s] = Spot::Empty;
                idle[slot.look].push(k);
                continue;
            }
            let Some(i) = self.index_of(t.cars[k].0) else {
                continue;
            };
            self.cars[i].kin = false;
            self.stand_at(i, slot.p, slot.f);
            let c = &mut self.cars[i];
            c.v = [0.0; 3];
            c.w = [0.0; 3];
            c.parked = true;
            c.asleep = true;
            t.spots[s] = Spot::Real;
            t.cars[k].1 = Some(s);
        }
        self.parked = Some(t);
    }
}
