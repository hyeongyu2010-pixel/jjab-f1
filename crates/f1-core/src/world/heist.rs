//! 슈퍼카 매장 털기: 유리, 경보, 훔친 차, 다시 채우기.

use super::*;
use crate::city::venue::{Pane, VenueKind};

/// 경보가 울리는 시간.
const ALARM: f64 = 40.0;
/// 이만큼 지나면 유리와 차가 돌아온다.
const RESTOCK: f64 = 240.0;
/// 유리가 깨지는 속도 (면에 수직, m/s).
const BREAK: f64 = 2.4;

/// 깨진 순간의 차의 속도와 그 뒤로 지난 시간. 그리는 쪽이 파편을 날린다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Break {
    pub v: [f64; 3],
    pub t: f64,
}

#[derive(Debug, Clone)]
pub struct Heist {
    /// [`crate::city::City::pads`] 순서의 차 `id`.
    pub(super) cars: Vec<usize>,
    /// 자리를 떠난 차.
    pub(super) gone: Vec<bool>,
    /// 깨진 유리 ([`crate::city::City::panes`] 순서).
    pub broken: Vec<Option<Break>>,
    /// 남은 경보 시간.
    pub alarm: f64,
    /// 마지막 사건 뒤로 지난 시간.
    since: f64,
}

impl Heist {
    /// 플레이어가 산 차는 다시 채우지 않는다.
    pub(super) fn sold(&mut self, id: usize) {
        for (c, g) in self.cars.iter_mut().zip(&mut self.gone) {
            if *c == id {
                *g = true;
                *c = usize::MAX;
            }
        }
    }
}

impl World {
    pub(crate) fn start_heist(&mut self) {
        let Some(city) = self.track.city.clone() else {
            return;
        };
        let mut cars = Vec::new();
        for pad in &city.pads {
            let i = self.add_car(SpecPatch::EMPTY, TyreId::Soft, pad.kind, None);
            self.entries[i].livery = Some(pad.paint.map(String::from));
            self.entries[i].badge = Badge::Civil;
            cars.push(self.cars[i].id);
        }
        self.heist = Some(Box::new(Heist {
            gone: vec![false; cars.len()],
            cars,
            broken: vec![None; city.panes.len()],
            alarm: 0.0,
            since: 0.0,
        }));
        for k in 0..city.pads.len() {
            self.stock(k);
        }
    }

    /// `k`번 자리에 차를 새것으로 세운다.
    fn stock(&mut self, k: usize) {
        let Some(city) = self.track.city.clone() else {
            return;
        };
        let id = self.heist.as_ref().map(|h| h.cars[k]);
        let Some(i) = id.and_then(|id| self.index_of(id)) else {
            return;
        };
        let pad = city.pads[k];
        let c = &mut self.cars[i];
        c.repair();
        c.v = [0.0; 3];
        c.w = [0.0; 3];
        c.speed = 0.0;
        c.driver = DriverKind::None;
        self.stand_at(i, pad.p, pad.f);
        let c = &mut self.cars[i];
        c.parked = true;
        c.asleep = true;
    }

    /// 매장에 서 있는, 아직 훔치지 않은 차인지.
    pub fn for_sale(&self, id: usize) -> bool {
        self.heist
            .as_ref()
            .is_some_and(|h| h.cars.iter().zip(&h.gone).any(|(&c, &g)| c == id && !g))
    }

    /// 플레이어가 차에 막 탔다.
    pub(crate) fn took(&mut self, id: usize) {
        if !self.for_sale(id) {
            return self.took_civil(id);
        }
        let Some(h) = self.heist.as_mut() else { return };
        if let Some(k) = h.cars.iter().position(|&c| c == id) {
            h.gone[k] = true;
        }
        h.alarm = ALARM;
        h.since = 0.0;
        let kind = self.car(id).map_or(VehicleId::F1, |c| c.kind);
        self.emit(EventKind::Theft { kind });
        self.panic(VenueKind::Showroom);
        self.crime(Crime::Showroom);
    }

    pub(crate) fn heist_tick(&mut self, h: f64) {
        let Some(mut t) = self.heist.take() else {
            return;
        };
        let Some(city) = self.track.city.clone() else {
            return;
        };
        for (k, pane) in city.panes.iter().enumerate() {
            match &mut t.broken[k] {
                Some(b) => b.t += h,
                None => self.pane(&mut t, k, pane),
            }
        }
        let was = (t.alarm * 2.0).ceil();
        t.alarm = (t.alarm - h).max(0.0);
        let shop = city.pads.first().map(|p| city.venues[p.venue]);
        if let Some(v) = shop {
            let at = [v.c[0], v.floor + 3.0, v.c[1]];
            if t.alarm > 0.0 && (t.alarm * 2.0).ceil() < was {
                self.emit(EventKind::Alarm { p: at });
            }
            let stolen = t
                .gone
                .iter()
                .zip(&t.cars)
                .any(|(&g, &c)| g && c != usize::MAX);
            let used = stolen || t.broken.iter().any(Option::is_some);
            if used {
                t.since += h;
            }
            // 멀리 가거나 오래 지나면 처음으로 되돌린다
            if used && self.tk % 60 == 0 {
                let eyes = self.eyes();
                let near = eyes
                    .iter()
                    .map(|e| hypot(e[0] - at[0], e[2] - at[2]))
                    .fold(f64::MAX, f64::min);
                if near > 260.0 && t.since > 20.0 || near > 90.0 && t.since > RESTOCK {
                    self.restock(&mut t, &city, &eyes);
                }
            }
        }
        self.heist = Some(t);
    }

    fn restock(&mut self, t: &mut Heist, city: &crate::city::City, eyes: &[[f64; 3]]) {
        self.calm_staff(VenueKind::Showroom);
        t.broken.fill(None);
        t.since = 0.0;
        t.alarm = 0.0;
        for k in 0..t.cars.len() {
            let id = t.cars[k];
            let Some(c) = self.car(id) else { continue };
            let unseen = eyes
                .iter()
                .all(|e| hypot(e[0] - c.p[0], e[2] - c.p[2]) > 120.0);
            let moved = Self::flat_dist(c.p, city.pads[k].p) > 0.3;
            if self.own(id) || c.rope.is_some() || c.towed || moved && !unseen {
                continue;
            }
            t.gone[k] = false;
            if self.last == Some(id) {
                self.last = None;
            }
            self.heist = Some(Box::new(t.clone()));
            self.stock(k);
        }
    }

    /// 유리 한 장: 빠른 차가 부수고, 느린 차와 사람은 막힌다.
    fn pane(&mut self, t: &mut Heist, k: usize, pane: &Pane) {
        let (dx, dz) = (pane.b[0] - pane.a[0], pane.b[1] - pane.a[1]);
        let l = hypot(dx, dz);
        let (tx, tz) = (dx / l, dz / l);
        let (nx, nz) = (-tz, tx);
        // `(면에서 떨어진 거리, 면을 따라간 거리)`
        let at = |x: f64, z: f64| {
            let (px, pz) = (x - pane.a[0], z - pane.a[1]);
            (px * nx + pz * nz, px * tx + pz * tz)
        };
        let mut smash = None;
        for c in &mut self.cars {
            if c.kin || c.towed || c.p[1] < pane.y0 - 1.0 || c.p[1] > pane.y1 {
                continue;
            }
            let (off, _) = at(c.p[0], c.p[2]);
            if off.abs() > c.d.hl + 1.5 {
                continue;
            }
            let side = if off >= 0.0 { 1.0 } else { -1.0 };
            let mut deep = 0.0_f64;
            for [a, b] in [
                [-1.0, -1.0],
                [1.0, -1.0],
                [1.0, 1.0],
                [-1.0, 1.0],
                [0.0, 1.0],
                [0.0, -1.0],
            ] {
                let (hx, hz) = (a * c.d.hw, b * c.d.hl);
                let q = at(
                    c.p[0] + c.r[0] * hx + c.r[2] * hz,
                    c.p[2] + c.r[6] * hx + c.r[8] * hz,
                );
                if q.0 * side < 0.0 && q.1 > 0.0 && q.1 < l {
                    deep = deep.max(-q.0 * side);
                }
            }
            if deep == 0.0 {
                continue;
            }
            let into = -(c.v[0] * nx + c.v[2] * nz) * side;
            if into > BREAK {
                smash = Some(c.v);
                c.v[0] *= 0.96;
                c.v[2] *= 0.96;
            } else {
                c.p[0] += nx * side * deep;
                c.p[2] += nz * side * deep;
                if into > 0.0 {
                    c.v[0] += nx * side * into;
                    c.v[2] += nz * side * into;
                }
            }
        }
        if let Some(v) = smash {
            t.broken[k] = Some(Break { v, t: 0.0 });
            t.since = 0.0;
            t.alarm = t.alarm.max(ALARM);
            self.emit(EventKind::Glass {
                a: [pane.a[0], pane.y0, pane.a[1]],
                b: [pane.b[0], pane.y1, pane.b[1]],
                v,
            });
            return;
        }
        for p in &mut self.players {
            let Some(q) = p.ped.as_mut().filter(|_| p.mode == PlayerMode::Foot) else {
                continue;
            };
            let (off, s) = at(q.ped.p[0], q.ped.p[2]);
            if off.abs() > 0.4 || s < -0.1 || s > l + 0.1 || q.ped.p[1] > pane.y1 {
                continue;
            }
            let side = if off >= 0.0 { 1.0 } else { -1.0 };
            q.ped.p[0] += nx * side * (0.4 - off.abs());
            q.ped.p[2] += nz * side * (0.4 - off.abs());
        }
    }
}
