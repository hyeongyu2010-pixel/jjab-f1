//! 은행 돈가방, 돈, 차고: 훔친 돈은 경찰을 따돌려야 내 돈이 된다.

use super::*;
use std::f64::consts::PI;

use crate::city::roads::roads;
use crate::city::venue::VenueKind;
use crate::jsmath::atan2;
use crate::paint::Paint;
use crate::ped::PedState;

/// 가방 하나의 돈과 다 채우는 데 걸리는 시간.
pub const BAG: u64 = 1_000_000_000;
const FILL: f64 = 12.0;
/// 털린 은행이 다시 문을 열 때까지.
const COOL: f64 = 240.0;
/// 도색 값.
pub const SPRAY: u64 = 3_000_000;
/// 금고 앞의 자리 (은행 좌표).
const VAULT: [f64; 2] = [0.0, -11.6];
/// 가질 수 있는 가장 많은 돈.
pub const RICH: u64 = 999_900_000_000;

/// 매장에서 파는 값. 팔지 않는 차는 `None`.
pub fn price(kind: VehicleId) -> Option<u64> {
    Some(match kind {
        VehicleId::Hk731 => 2_800_000_000,
        VehicleId::Hyper => 2_400_000_000,
        VehicleId::Sky => 1_800_000_000,
        VehicleId::Nero => 1_600_000_000,
        VehicleId::Verm => 1_400_000_000,
        VehicleId::Stella => 1_200_000_000,
        VehicleId::Alpen => 900_000_000,
        VehicleId::Silver => 800_000_000,
        VehicleId::Volt => 700_000_000,
        _ => return None,
    })
}

#[derive(Debug, Clone)]
pub struct Purse {
    pub money: u64,
    /// 아직 경찰을 따돌리지 못한 돈.
    pub loot: u64,
    /// 가방이 찬 정도 (0..1).
    pub fill: f64,
    /// 지금 담고 있는 플레이어.
    pub filling: Option<usize>,
    /// 내 차고의 차와 그 `id`.
    pub garage: Vec<(VehicleId, usize)>,
    /// 은행이 다시 열릴 때까지 남은 시간.
    pub shut: f64,
    /// 한 번 더 누르면 살 차와 남은 시간.
    pub offer: Option<(usize, f64)>,
    alarm: f64,
    next: usize,
    wait: f64,
}

/// [`World::deal`]을 누르면 생기는 일.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deal {
    /// 살 수 있는 차의 `id`.
    Buy(usize),
    Paint,
    /// 차고의 다음 차를 부른다.
    Call,
}

/// 거래가 안 된 까닭.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Wanted,
    Owned,
    /// 모자라는 돈.
    Money(u64),
    /// 경찰이 도색 가게에 들어오는 것을 봤다.
    Seen,
}

impl World {
    pub(crate) fn start_purse(&mut self) {
        let Some(city) = self.track.city.clone() else {
            return;
        };
        let mut garage = Vec::new();
        for (kind, paint) in self.options.garage.clone() {
            if price(kind).is_none() || garage.iter().any(|g: &(VehicleId, usize)| g.0 == kind) {
                continue;
            }
            let i = self.add_car(SpecPatch::EMPTY, TyreId::Soft, kind, None);
            let pad = city.pads.iter().find(|p| p.kind == kind);
            self.entries[i].livery = pad.map(|p| p.paint.map(String::from));
            self.repaint(i, paint);
            self.cars[i].driver = DriverKind::None;
            self.stow(i);
            garage.push((kind, self.cars[i].id));
        }
        self.purse = Some(Box::new(Purse {
            money: self.options.money.min(RICH),
            loot: 0,
            fill: 0.0,
            filling: None,
            garage,
            shut: 0.0,
            offer: None,
            alarm: 0.0,
            next: 0,
            wait: 0.0,
        }));
    }

    /// 금고 앞에 서 있는지.
    pub fn at_vault(&self, n: usize) -> bool {
        let (Some(p), Some(city)) = (self.players.get(n), &self.track.city) else {
            return false;
        };
        let (Some(q), Some(v)) = (&p.ped, city.venue(VenueKind::Bank)) else {
            return false;
        };
        let at = v.local(q.ped.p[0], q.ped.p[2]);
        self.purse.is_some()
            && p.mode == PlayerMode::Foot
            && p.tr.is_none()
            && q.ped.state == PedState::Ground
            && hypot(at[0] - VAULT[0], at[1] - VAULT[1]) < 2.1
            && (q.ped.p[1] - v.floor).abs() < 1.5
    }

    /// 지금 누르면 되는 거래.
    pub fn deal_near(&self, n: usize) -> Option<Deal> {
        let purse = self.purse.as_ref()?;
        let p = self.players.get(n)?;
        if p.tr.is_some() {
            return None;
        }
        if p.mode == PlayerMode::Foot {
            let q = p.ped.as_ref()?.ped.p;
            let far = |i: usize| {
                let d = self.door(i, Some(q));
                hypot(d[0] - q[0], d[2] - q[2])
            };
            let best = (0..self.cars.len())
                .filter(|&i| {
                    let c = &self.cars[i];
                    self.for_sale(c.id) && (c.p[1] - q[1]).abs() < 2.5 && far(i) < 4.6
                })
                .min_by(|&a, &b| far(a).total_cmp(&far(b)));
            if let Some(i) = best {
                return Some(Deal::Buy(self.cars[i].id));
            }
        } else if let Some(c) = p.car.and_then(|id| self.car(id)) {
            let shop = self.track.city.as_ref()?.venue(VenueKind::Paint)?;
            if c.speed < 1.5 && c.air == 0 && shop.inside(c.p[0], c.p[2], 1.0) {
                return Some(Deal::Paint);
            }
        }
        (!purse.garage.is_empty() && self.wanted() == 0).then_some(Deal::Call)
    }

    /// 사거나 부른다. 도색이면 창을 열 차례라 `true`.
    pub fn deal(&mut self, n: usize) -> bool {
        let Some(deal) = self.deal_near(n) else {
            return false;
        };
        let sw = std::mem::replace(&mut self.sw, n);
        let open = match deal {
            Deal::Buy(id) => {
                self.buy(id);
                false
            }
            Deal::Paint => {
                let refused = self.spray_refused();
                if let Some(why) = refused {
                    self.emit(EventKind::Refused { why });
                }
                refused.is_none()
            }
            Deal::Call => {
                self.call_own(n);
                false
            }
        };
        self.sw = sw;
        open
    }

    fn buy(&mut self, id: usize) {
        let Some(kind) = self.car(id).map(|c| c.kind) else {
            return;
        };
        let (Some(cost), Some(p)) = (price(kind), self.purse.as_ref()) else {
            return;
        };
        let why = if self.wanted() > 0 {
            Some(Refusal::Wanted)
        } else if p.garage.iter().any(|g| g.0 == kind) {
            Some(Refusal::Owned)
        } else if p.money < cost {
            Some(Refusal::Money(cost - p.money))
        } else {
            None
        };
        if let Some(why) = why {
            return self.emit(EventKind::Refused { why });
        }
        let sure = p.offer.is_some_and(|o| o.0 == id);
        let Some(p) = self.purse.as_mut() else { return };
        if !sure {
            p.offer = Some((id, 5.0));
            return;
        }
        p.offer = None;
        p.money -= cost;
        p.garage.push((kind, id));
        if let Some(h) = self.heist.as_mut() {
            h.sold(id);
        }
        // 매장 앞 길가에 내놓는다
        let front = self
            .track
            .city
            .as_ref()
            .and_then(|c| c.venue(VenueKind::Showroom))
            .map(|v| {
                let [x, z] = v.world(-6.4, v.half[1] + 14.0);
                [x, v.floor, z]
            });
        if let (Some(i), Some(at)) = (self.index_of(id), front) {
            self.entries[i].badge = Badge::None;
            self.deliver(i, at, 0.0);
        }
        self.emit(EventKind::Bought { kind });
        self.emit(EventKind::Wallet);
    }

    /// `at`에서 `gap` 넘게 떨어진 가까운 차로에 세운다.
    fn deliver(&mut self, i: usize, at: [f64; 3], gap: f64) -> bool {
        let r = roads();
        let (lane, s) = r.nearest(at);
        let path = &r.lanes[lane].path;
        let id = self.cars[i].id;
        let spot = (0..14).find_map(|k| {
            for side in [1.0, -1.0] {
                let s = s + side * (gap + f64::from(k) * 5.0);
                if s < 3.0 || s > path.len - 3.0 {
                    continue;
                }
                let (p, f) = path.at(s);
                let free = self.cars.iter().all(|c| {
                    c.id == id || (c.p[1] - p[1]).abs() > 3.0 || Self::flat_dist(c.p, p) > 5.5
                });
                if free {
                    return Some((p, f));
                }
            }
            None
        });
        let Some((p, f)) = spot else { return false };
        self.unhook(id);
        self.cars[i].repair();
        self.stand_at(i, p, f);
        let c = &mut self.cars[i];
        (c.v, c.w, c.speed) = ([0.0; 3], [0.0; 3], 0.0);
        c.driver = DriverKind::None;
        c.parked = true;
        c.asleep = true;
        c.kin = false;
        true
    }

    fn call_own(&mut self, n: usize) {
        let Some(mut t) = self.purse.take() else {
            return;
        };
        let pl = &self.players[n];
        let me = match (pl.mode, &pl.ped, pl.car.and_then(|id| self.car(id))) {
            (PlayerMode::Foot, Some(q), _) => q.ped.p,
            (_, _, Some(c)) => c.p,
            _ => {
                self.purse = Some(t);
                return;
            }
        };
        if t.wait <= 0.0 {
            for k in 0..t.garage.len() {
                let (kind, id) = t.garage[(t.next + k) % t.garage.len()];
                let Some(i) = self.index_of(id).filter(|_| !self.own(id)) else {
                    continue;
                };
                if self.deliver(i, me, 9.0) {
                    t.next = (t.next + k + 1) % t.garage.len();
                    t.wait = 2.0;
                    self.emit(EventKind::Called { kind });
                    break;
                }
            }
        }
        self.purse = Some(t);
    }

    fn spray_refused(&self) -> Option<Refusal> {
        let p = self.purse.as_ref()?;
        if self
            .police
            .as_ref()
            .is_some_and(|q| q.level > 0 && q.hidden < 2.0)
        {
            Some(Refusal::Seen)
        } else if p.money < SPRAY {
            Some(Refusal::Money(SPRAY - p.money))
        } else {
            None
        }
    }

    /// 도색 가게에서 칠한다. 훔친 차가 아니면 그 종류를 돌려준다.
    pub fn spray(&mut self, n: usize, paint: Option<Paint>) -> Option<VehicleId> {
        if self.deal_near(n) != Some(Deal::Paint) || self.spray_refused().is_some() {
            return None;
        }
        let id = self.players[n].car?;
        let i = self.index_of(id)?;
        self.purse.as_mut()?.money -= SPRAY;
        self.repaint(i, paint);
        self.forgive();
        let sw = std::mem::replace(&mut self.sw, n);
        self.emit(EventKind::Painted);
        self.emit(EventKind::Wallet);
        self.sw = sw;
        let mine =
            self.players[n].me == id || self.purse.as_ref()?.garage.iter().any(|g| g.1 == id);
        mine.then_some(self.cars[i].kind)
    }

    pub(crate) fn purse_tick(&mut self, h: f64) {
        let Some(mut t) = self.purse.take() else {
            return;
        };
        t.wait -= h;
        t.shut = (t.shut - h).max(0.0);
        if let Some(o) = &mut t.offer {
            o.1 -= h;
            if o.1 <= 0.0 {
                t.offer = None;
            }
        }
        self.purse = Some(t.clone());
        let bank = self
            .track
            .city
            .as_ref()
            .and_then(|c| c.venue(VenueKind::Bank).copied());
        let at = (0..self.players.len()).find(|&n| self.at_vault(n));
        let hold = at.filter(|&n| self.players[n].input.hold && t.fill < 1.0);
        if let (Some(n), true) = (hold, t.shut <= 0.0 || t.fill > 0.0) {
            if t.fill <= 0.0 {
                t.alarm = 40.0;
                let sw = std::mem::replace(&mut self.sw, n);
                self.emit(EventKind::Robbery);
                self.panic(VenueKind::Bank);
                self.crime(Crime::Bank);
                self.sw = sw;
            }
            // 돈 탁자를 보고 선다
            if let (Some(p), Some(v)) = (self.players[n].ped.as_mut(), bank) {
                let [x, z] = v.turn(0.0, -1.0);
                let by = (atan2(-x, -z) - p.ped.yaw + PI).rem_euclid(2.0 * PI) - PI;
                p.ped.yaw += by * (h * 7.0).min(1.0);
            }
            let more = (h / FILL).min(1.0 - t.fill);
            t.fill += more;
            t.loot += (more * BAG as f64) as u64;
            if t.fill >= 1.0 - 1e-9 {
                t.fill = 1.0;
                let sw = std::mem::replace(&mut self.sw, n);
                self.crime(Crime::FullBag);
                self.sw = sw;
            }
            t.filling = Some(n);
        } else {
            t.filling = None;
        }
        if let Some(v) = bank {
            let was = (t.alarm * 2.0).ceil();
            t.alarm = (t.alarm - h).max(0.0);
            if t.alarm > 0.0 && (t.alarm * 2.0).ceil() < was {
                self.emit(EventKind::Alarm {
                    p: [v.c[0], v.floor + 3.0, v.c[1]],
                });
            }
            let far = self
                .eyes()
                .iter()
                .map(|e| hypot(e[0] - v.c[0], e[2] - v.c[1]))
                .fold(f64::MAX, f64::min);
            // 은행을 떠나면 가방을 닫는다
            if t.fill > 0.0 && far > 40.0 {
                t.fill = 0.0;
                t.shut = COOL;
            }
            if t.shut > 0.0 && t.shut <= h * 1.5 || t.shut <= 0.0 && t.fill <= 0.0 && far > 90.0 {
                self.calm_staff(VenueKind::Bank);
            }
            if t.loot > 0 && t.fill <= 0.0 && far > 60.0 && self.wanted() == 0 {
                // 백만원 단위로 맞춘다
                let sum = (std::mem::take(&mut t.loot) + 500_000) / 1_000_000 * 1_000_000;
                t.money = (t.money + sum).min(RICH);
                self.purse = Some(t);
                self.emit(EventKind::Secured { sum });
                self.emit(EventKind::Wallet);
                return;
            }
        }
        self.purse = Some(t);
    }
}
