//! 해온 경찰: 수배 단계, 추격, 포위와 검거. 도시의 자유 주행에만 있다.

use super::*;
use std::f64::consts::PI;

use crate::city::roads::{roads, Turn};
use crate::jsmath::{atan2, cos};
use crate::ped::PedState;

/// 한꺼번에 움직이는 경찰차.
const UNITS: usize = 6;
/// 경찰이 알아보는 거리.
const SIGHT: f64 = 115.0;
/// 단계마다 놓칠 때까지 숨어 있어야 하는 시간.
const EVADE: [f64; 4] = [0.0, 14.0, 20.0, 28.0];

/// 신고를 받은 경찰이 자리를 알고 달려오는 시간.
const DISPATCH: f64 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Crime {
    /// 은행의 돈을 담기 시작했다.
    Bank,
    /// 가방을 가득 채웠다.
    FullBag,
    /// 매장 털이.
    Showroom,
    /// 경찰이 보는 앞에서 남의 차를 뺏었다.
    TakeCar,
    /// 경찰차를 훔쳤거나 들이받았다.
    Officer,
    /// 다른 차를 들이받았다.
    Ram,
    /// 사람을 쳤다.
    Person,
}

#[derive(Debug, Clone)]
struct Unit {
    id: usize,
    on: bool,
    route: Vec<[f64; 2]>,
    /// 길을 다시 찾을 때까지 남은 시간.
    plan: f64,
    stuck: f64,
    /// 후진하는 남은 시간.
    back: f64,
    /// 길을 막고 서 있는 남은 시간.
    block: f64,
    /// 막힌 뒤에 돌아가는 쪽 (-1, 1)과 그렇게 도는 남은 시간.
    side: f64,
    around: f64,
}

#[derive(Debug, Clone)]
pub struct Police {
    /// 별의 수 0..=3.
    pub level: u8,
    /// 마지막으로 본 자리와 뒤지는 반지름.
    pub seen: [f64; 3],
    pub radius: f64,
    /// 경찰의 눈을 벗어난 시간.
    pub hidden: f64,
    /// 포위된 정도 0..=1.
    pub caught: f64,
    /// 검거 뒤에 화면을 가리는 남은 시간.
    pub busted: f64,
    /// 쌓인 잘못. 1이면 별이 하나 는다.
    heat: f64,
    units: Vec<Unit>,
    /// 쫓기는 플레이어와 그가 탄 차.
    who: usize,
    ride: Option<usize>,
    /// 다음 바리케이드까지 남은 시간.
    wall: f64,
    /// 새 경찰차가 나올 때까지 남은 시간.
    next: f64,
    /// 같은 충돌을 두 번 세지 않는다.
    calm: f64,
}

impl Police {
    /// 별이 깜빡이는 중인지: 놓치기 직전까지 시야 밖이다.
    pub fn searching(&self) -> bool {
        self.level > 0 && self.hidden > 0.5
    }

    /// 지금 쫓는 차들.
    pub fn active(&self) -> impl Iterator<Item = usize> + '_ {
        self.units.iter().filter(|u| u.on).map(|u| u.id)
    }
}

pub(super) const LIVERY: [&str; 3] = ["#f1f3f5", "#17305c", "#2f7fe0"];

impl World {
    pub(crate) fn start_police(&mut self) {
        if !self.options.police {
            return;
        }
        let mut units = Vec::new();
        for k in 0..UNITS {
            let kind = [
                VehicleId::Sedan,
                VehicleId::Suv,
                VehicleId::Sedan,
                VehicleId::Silver,
                VehicleId::Silver,
                VehicleId::Suv,
            ][k];
            let i = self.add_car(SpecPatch::EMPTY, TyreId::Soft, kind, None);
            self.entries[i].livery = Some(LIVERY.map(String::from));
            self.cars[i].soft = true;
            self.entries[i].badge = Badge::Police;
            units.push(Unit {
                id: self.cars[i].id,
                on: false,
                route: Vec::new(),
                plan: 0.0,
                stuck: 0.0,
                back: 0.0,
                block: 0.0,
                side: 1.0,
                around: 0.0,
            });
            self.stow(i);
        }
        self.police = Some(Box::new(Police {
            level: 0,
            seen: [0.0; 3],
            radius: 0.0,
            hidden: 0.0,
            caught: 0.0,
            busted: 0.0,
            heat: 0.0,
            units,
            who: 0,
            ride: None,
            wall: 12.0,
            next: 0.0,
            calm: 0.0,
        }));
    }

    pub fn wanted(&self) -> u8 {
        self.police.as_ref().map_or(0, |p| p.level)
    }

    /// 쫓기는 사람의 자리와 속도.
    fn suspect(&self, who: usize) -> Option<([f64; 3], [f64; 3])> {
        let p = self.players.get(who)?;
        match (p.car.and_then(|id| self.car(id)), &p.ped) {
            (Some(c), _) => Some((c.p, c.v)),
            (None, Some(q)) => Some((q.ped.p, q.ped.v)),
            _ => None,
        }
    }

    /// 매장 밖에서 남의 차에 탔다.
    pub(crate) fn took_civil(&mut self, id: usize) {
        let Some(e) = self.entry(id) else { return };
        match e.badge {
            Badge::Police => self.crime(Crime::Officer),
            Badge::Civil | Badge::Taxi => {
                let Some(me) = self.car(id).map(|c| c.p) else {
                    return;
                };
                if self.witness(me, 60.0) {
                    self.crime(Crime::TakeCar);
                }
            }
            Badge::None => {}
        }
        // 안 보이는 데서 갈아타면 더 빨리 놓친다
        if let Some(p) = &mut self.police {
            if p.hidden > 1.0 {
                p.hidden += 7.0;
                p.radius += 60.0;
            }
        }
    }

    /// `p`를 볼 수 있는 경찰차가 `reach` 안에 있는지.
    fn witness(&self, p: [f64; 3], reach: f64) -> bool {
        let Some(city) = &self.track.city else {
            return false;
        };
        self.cars.iter().zip(&self.entries).any(|(c, e)| {
            e.badge == Badge::Police
                && c.driver == DriverKind::Ai
                && !c.dead
                && Self::flat_dist(c.p, p) < reach
                && (c.p[1] - p[1]).abs() < 12.0
                && city.sees([c.p[0], c.p[1] + 0.9, c.p[2]], [p[0], p[1] + 0.8, p[2]])
        })
    }

    pub(crate) fn crime(&mut self, crime: Crime) {
        let who = self.sw;
        let Some((at, _)) = self.suspect(who) else {
            return;
        };
        let seen = self.witness(at, SIGHT);
        let Some(p) = &mut self.police else { return };
        if p.busted > 0.0 {
            return;
        }
        let before = p.level;
        match crime {
            Crime::Showroom | Crime::Bank => p.level = p.level.max(2),
            Crime::FullBag => p.level = 3,
            Crime::TakeCar => p.level = p.level.max(1),
            Crime::Officer if p.level == 0 => p.level = 1,
            Crime::Officer => p.heat += 0.3,
            Crime::Ram => p.heat += if seen { 0.3 } else { 0.14 },
            Crime::Person => p.heat += if seen { 0.6 } else { 0.4 },
        }
        if p.heat >= 1.0 {
            p.heat = 0.0;
            p.level = (p.level + 1).min(3);
        }
        if p.level > before {
            p.who = who;
            p.seen = at;
            p.radius = 70.0;
            // 신고를 받고 오는 동안은 자리를 알고 있다
            p.hidden = -DISPATCH;
            p.next = if before == 0 { 1.2 } else { p.next };
            let level = p.level;
            self.emit(EventKind::Wanted { level });
        }
    }

    pub(crate) fn police_tick(&mut self, h: f64) {
        let Some(mut t) = self.police.take() else {
            return;
        };
        t.heat = (t.heat - 0.012 * h).max(0.0);
        t.calm = (t.calm - h).max(0.0);
        if t.busted > 0.0 {
            t.busted -= h;
            if t.busted < 1.4 && t.level > 0 {
                self.release(&mut t);
            }
            self.police = Some(t);
            return;
        }
        self.police = Some(t);
        self.bumps();
        let hurt = self
            .crowd
            .as_ref()
            .map_or(0, |c| c.struck.iter().filter(|s| self.own(s.1)).count());
        for _ in 0..hurt {
            self.crime(Crime::Person);
        }
        let Some(mut t) = self.police.take() else {
            return;
        };
        if t.level > 0 {
            if let Some((at, v)) = self.suspect(t.who) {
                if self.on_circuit(at) {
                    self.give_up(&mut t, h);
                } else {
                    self.pursue(&mut t, at, v, h);
                }
            }
        } else {
            self.dismiss(&mut t);
        }
        self.police = Some(t);
    }

    /// 플레이어가 들이받은 것을 센다.
    fn bumps(&mut self) {
        if self.police.as_ref().is_none_or(|p| p.calm > 0.0) {
            return;
        }
        for s in 0..self.players.len() {
            let Some(i) = self.players[s].car.and_then(|id| self.index_of(id)) else {
                continue;
            };
            let c = &self.cars[i];
            if c.hit < 2.2 {
                continue;
            }
            let mut found = None;
            for (o, e) in self.cars.iter().zip(&self.entries) {
                if o.id == c.id || o.hit < 0.9 || o.parked && o.speed < 0.3 {
                    continue;
                }
                let r = o.d.hl + c.d.hl + 1.0;
                if Self::flat_dist(o.p, c.p) < r && (o.p[1] - c.p[1]).abs() < 1.6 {
                    let crime = if e.badge == Badge::Police {
                        Crime::Officer
                    } else {
                        Crime::Ram
                    };
                    // 쫓아오는 경찰이 와서 박은 것은 잘못이 아니다
                    if crime == Crime::Ram || c.speed > o.speed + 2.0 || self.wanted() == 0 {
                        found = Some(crime);
                    }
                    break;
                }
            }
            if let Some(crime) = found {
                if let Some(p) = &mut self.police {
                    p.calm = 0.8;
                }
                let sw = std::mem::replace(&mut self.sw, s);
                self.crime(crime);
                self.sw = sw;
            }
        }
    }

    fn pursue(&mut self, t: &mut Police, at: [f64; 3], v: [f64; 3], h: f64) {
        let speed = hypot(v[0], v[2]);
        let ride = self.players[t.who].car;
        if self.tk % 12 == 0 {
            let reach = SIGHT + speed.min(60.0);
            if self.witness(at, reach) {
                t.seen = at;
                t.hidden = 0.0;
                t.radius = 60.0;
            } else {
                t.hidden += 12.0 * h;
                if t.hidden < 0.0 {
                    t.seen = at;
                }
                t.radius = (t.radius + 12.0 * h * (5.0 + speed * 0.12)).min(330.0);
            }
        }
        t.ride = ride;
        if t.hidden > EVADE[usize::from(t.level)] {
            t.level = 0;
            t.heat = 0.0;
            t.caught = 0.0;
            self.emit(EventKind::Evaded);
            return;
        }
        // 나올 차 채우기
        let want = [0, 2, 4, UNITS][usize::from(t.level)];
        t.next -= h;
        if t.next <= 0.0 && self.tk % 10 == 0 {
            if let Some(k) = (0..UNITS).find(|&k| !t.units[k].on) {
                if t.units.iter().filter(|u| u.on).count() < want {
                    t.next = if self.send(t, k, at, v) { 2.2 } else { 0.3 };
                }
            }
        }
        t.wall -= h;
        if t.level == 3 && t.wall <= 0.0 && speed > 16.0 && t.hidden < 1.0 && self.tk % 20 == 0 {
            t.wall = if self.barricade(t, at, v) { 24.0 } else { 1.0 };
        }
        let mut close = 0;
        for k in 0..UNITS {
            if t.units[k].on && self.drive_unit(t, k, at, v, h) {
                close += 1;
            }
        }
        // 멈춰 선 채 둘러싸이면 검거
        let foot = ride.is_none();
        let held = close > 0 && speed < if foot { 7.0 } else { 1.6 };
        let need = if foot { 1.8 } else { 3.2 };
        t.caught = if held {
            t.caught + h / need
        } else {
            (t.caught - h * 0.7).max(0.0)
        };
        if t.caught >= 1.0 {
            t.caught = 0.0;
            t.busted = 3.4;
            self.emit(EventKind::Busted);
        }
    }

    /// `k`번 경찰차를 쫓기는 사람 둘레의 보이지 않는 차로에 내보낸다.
    fn send(&mut self, t: &mut Police, k: usize, at: [f64; 3], v: [f64; 3]) -> bool {
        let r = roads();
        let speed = hypot(v[0], v[2]);
        let eyes = self.eyes();
        // 숨은 사람은 마지막으로 본 자리에서 찾는다
        let around = if t.hidden > 2.0 { t.seen } else { at };
        let reach = (190.0 + speed * 2.6).min(430.0);
        let near: Vec<usize> = (0..r.lanes.len())
            .filter(|&l| {
                let pts = &r.lanes[l].path.pts;
                pts.iter().step_by(4).any(|p| {
                    let d = hypot(p[0] - around[0], p[2] - around[2]);
                    d > 95.0 && d < reach
                })
            })
            .collect();
        for _ in 0..if near.is_empty() { 0 } else { 60 } {
            let lane = near[(self.rng.next_f64() * near.len() as f64) as usize % near.len()];
            let path = &r.lanes[lane].path;
            let s = self.rng.next_f64() * path.len;
            let (p, f) = path.at(s);
            let (dx, dz) = (p[0] - around[0], p[2] - around[2]);
            let d = hypot(dx, dz);
            if d > reach || d < 95.0 {
                continue;
            }
            // 빠른 차는 앞에서 맞는다
            if speed > 24.0 && (dx * v[0] + dz * v[2]) / (d * speed) < 0.35 {
                continue;
            }
            // 쫓는 쪽을 보고 있어야 한다
            if -(dx * f[0] + dz * f[1]) / d < 0.0 || !self.hidden(&eyes, p) || !self.room(p, 8.0) {
                continue;
            }
            self.launch(t, k, p, f, 11.0);
            t.units[k].block = 0.0;
            return true;
        }
        false
    }

    fn room(&self, p: [f64; 3], gap: f64) -> bool {
        self.cars
            .iter()
            .all(|c| (c.p[1] - p[1]).abs() > 3.0 || Self::flat_dist(c.p, p) > gap + c.d.hl)
    }

    fn launch(&mut self, t: &mut Police, k: usize, p: [f64; 3], f: [f64; 2], v: f64) {
        let Some(i) = self.index_of(t.units[k].id) else {
            return;
        };
        self.cars[i].repair();
        self.cars[i].kin = false;
        self.stand_at(i, p, f);
        let c = &mut self.cars[i];
        c.parked = false;
        c.asleep = false;
        c.driver = DriverKind::Ai;
        c.lit = true;
        c.auto = true;
        c.tc_on = true;
        c.abs_on = true;
        c.gear = 1;
        c.v = [f[0] * v, 0.0, f[1] * v];
        let om = v / c.d.rw;
        for w in &mut c.wh {
            w.om = om;
        }
        let u = &mut t.units[k];
        (u.on, u.stuck, u.back, u.plan) = (true, 0.0, 0.0, 0.0);
        u.route.clear();
    }

    /// 달아나는 길 앞을 두 대로 막는다.
    fn barricade(&mut self, t: &mut Police, at: [f64; 3], v: [f64; 3]) -> bool {
        let r = roads();
        let speed = hypot(v[0], v[2]);
        let (mut lane, s) = r.nearest(at);
        let ahead = |f: [f64; 2]| (f[0] * v[0] + f[1] * v[2]) / speed;
        if ahead(r.lanes[lane].path.at(s).1) < 0.6 {
            return false;
        }
        let mut left = (speed * 4.2).clamp(150.0, 380.0) + s;
        while left > r.lanes[lane].path.len {
            left -= r.lanes[lane].path.len;
            let next = r.lanes[lane]
                .next
                .iter()
                .find(|&&l| r.links[l].turn == Turn::Straight);
            let Some(&l) = next else { return false };
            left -= r.links[l].path.len;
            lane = r.links[l].to;
        }
        let path = &r.lanes[lane].path;
        let (p, f) = path.at(left.clamp(12.0, (path.len - 12.0).max(12.0)));
        if !self.hidden(&self.eyes(), p) {
            return false;
        }
        // 가장 먼 두 대를 쓴다
        let mut far: Vec<(f64, usize)> = (0..UNITS)
            .map(|k| {
                let c = self.car(t.units[k].id);
                let d = c.map_or(0.0, |c| Self::flat_dist(c.p, at));
                (if t.units[k].on { d } else { 1e6 }, k)
            })
            .filter(|u| u.0 > 120.0)
            .collect();
        far.sort_by(|a, b| b.0.total_cmp(&a.0));
        if far.len() < 2 {
            return false;
        }
        let side = [-f[1], f[0]];
        for (n, &(_, k)) in far.iter().take(2).enumerate() {
            let q = if n == 0 { -1.6 } else { 3.6 };
            let at = [p[0] + side[0] * q, p[1], p[2] + side[1] * q];
            let dir = if n == 0 { side } else { [-side[0], -side[1]] };
            // 살짝 비스듬히 선다
            let g = [dir[0] * 0.92 - f[0] * 0.39, dir[1] * 0.92 - f[1] * 0.39];
            if self.room(at, 4.0) {
                self.launch(t, k, at, g, 0.0);
                t.units[k].block = 22.0;
            }
        }
        true
    }

    /// 경찰차 한 대를 몬다. 쫓기는 사람을 가까이서 붙잡고 있으면 참.
    fn drive_unit(&mut self, t: &mut Police, k: usize, at: [f64; 3], v: [f64; 3], h: f64) -> bool {
        let Some(i) = self.index_of(t.units[k].id) else {
            return false;
        };
        let (own, hung) = (self.own(t.units[k].id), self.cars[i].rope.is_some());
        let c = &self.cars[i];
        let d = Self::flat_dist(c.p, at);
        let speed = hypot(v[0], v[2]);
        if own || c.driver != DriverKind::Ai {
            t.units[k].on = false;
            return false;
        }
        let sight = self.tk % 25 == k as u64 && {
            let eyes = self.eyes();
            let p = c.p;
            self.hidden(&eyes, p)
        };
        let c = &self.cars[i];
        let gone = c.dead || c.r[4] < 0.3 || t.units[k].stuck > 5.0;
        if sight && !hung && (d > 330.0 + speed * 2.0 || gone || d > 240.0 && t.hidden > 3.0) {
            t.units[k].on = false;
            self.stow(i);
            t.next = t.next.min(1.0);
            return false;
        }
        if c.dead {
            let c = &mut self.cars[i];
            (c.thr, c.brk, c.steer) = (0.0, 1.0, 0.0);
            return false;
        }
        if (self.tk + k as u64 * 17) % 75 == 0 {
            let p = c.p;
            self.emit(EventKind::Siren { p });
        }
        let c = &self.cars[i];
        let u = &mut t.units[k];
        if u.block > 0.0 {
            u.block -= h;
            // 지나갔으면 쫓아간다
            let past = d < 60.0 && {
                let (dx, dz) = (c.p[0] - at[0], c.p[2] - at[2]);
                dx * v[0] + dz * v[2] < 0.0
            };
            if past || speed < 8.0 && d < 60.0 {
                u.block = 0.0;
            }
            let c = &mut self.cars[i];
            (c.thr, c.brk, c.steer) = (0.0, 1.0, 0.0);
            return false;
        }
        // 볼 수 있으면 곧장, 아니면 길을 따라간다
        let p = c.p;
        let f = [-c.r[2], -c.r[8]];
        let cv = c.v_f;
        let right = [-f[1], f[0]];
        let known = t.hidden < 1.0;
        let line = known
            && d < 90.0
            && self
                .track
                .city
                .as_ref()
                .is_some_and(|q| q.sees([p[0], p[1] + 0.4, p[2]], [at[0], at[1] + 0.4, at[2]]));
        let u = &mut t.units[k];
        let mut vmax: f64 = [30.0, 40.0, 50.0, 62.0][usize::from(t.level)];
        let mut bend = 1e3_f64;
        let target = if line {
            u.route.clear();
            // 자리를 나눠 옆과 앞을 막는다
            let l = speed.max(0.1);
            let dir = if speed > 3.0 {
                [v[0] / l, v[2] / l]
            } else {
                [(at[0] - p[0]) / d.max(0.1), (at[2] - p[2]) / d.max(0.1)]
            };
            let lat = [-dir[1], dir[0]];
            let seat = [
                [-3.4, 0.0],
                [1.0, 2.7],
                [1.0, -2.7],
                [4.6, 0.8],
                [-3.6, 2.6],
                [-3.6, -2.6],
            ][k];
            let lead = (d / (cv.abs() + 12.0)).min(1.2);
            let reach = if speed > 3.0 { 1.0 } else { 0.7 };
            // 가까이서는 들이받지 않고 밀어붙인다
            vmax = vmax.min(speed + 1.8 + (d - 7.0).max(0.0) * 0.45);
            if speed < 2.0 && d < 7.2 {
                vmax = 0.0;
            }
            [
                at[0] + v[0] * lead + (dir[0] * seat[0] * 1.6 + lat[0] * seat[1]) * reach,
                at[2] + v[2] * lead + (dir[1] * seat[0] * 1.6 + lat[1] * seat[1]) * reach,
            ]
        } else {
            u.plan -= h;
            if u.plan <= 0.0 || u.route.is_empty() {
                u.plan = 1.6 + k as f64 * 0.13;
                let goal = if known {
                    [at[0] + v[0] * 1.5, at[2] + v[2] * 1.5]
                } else {
                    // 마지막으로 본 자리 둘레를 나눠서 뒤진다
                    let a = k as f64 * 1.05 + (self.tk / 1500) as f64 * 1.7;
                    let (s, c) = (sin(a), cos(a));
                    let r = if k < 2 { 0.0 } else { t.radius * 0.7 };
                    [t.seen[0] + c * r, t.seen[2] + s * r]
                };
                u.route = roads().route(p, goal);
            }
            // 가장 가까운 점부터 앞을 본다
            let near = (0..u.route.len())
                .min_by(|&a, &b| {
                    let d = |k: usize| hypot(u.route[k][0] - p[0], u.route[k][1] - p[2]);
                    d(a).total_cmp(&d(b))
                })
                .unwrap_or(0);
            u.route.drain(..near);
            let look = (5.0 + cv.abs() * 0.5).max(7.0);
            let mut left = look;
            let mut go = [at[0], at[2]];
            let mut prev = [p[0], p[2]];
            let mut run = 0.0;
            for (n, q) in u.route.iter().enumerate() {
                let l = hypot(q[0] - prev[0], q[1] - prev[1]);
                if left > 0.0 {
                    go = *q;
                    left -= l;
                }
                run += l;
                // 앞의 굽이에 맞춰 미리 줄인다
                if n > 0 && n + 1 < u.route.len() && run < 90.0 {
                    let m = u.route[n + 1];
                    let (a, b) = ([q[0] - prev[0], q[1] - prev[1]], [m[0] - q[0], m[1] - q[1]]);
                    let (la, lb) = (hypot(a[0], a[1]).max(0.1), hypot(b[0], b[1]).max(0.1));
                    let turn = ((a[0] * b[1] - a[1] * b[0]) / (la * lb)).abs().max(1e-4);
                    let corner = (8.0 * (la + lb) * 0.5 / turn).sqrt();
                    bend = bend.min((corner * corner + 2.0 * 7.0 * (run - 4.0).max(0.0)).sqrt());
                }
                prev = *q;
            }
            go
        };
        // 앞을 막는 차를 옆으로 비켜 간다
        let mut shift = 0.0_f64;
        let mut slow = 1e3_f64;
        let me = t.ride;
        for (n, o) in self.cars.iter().enumerate() {
            if n == i || Some(o.id) == me || (o.p[1] - p[1]).abs() > 2.5 {
                continue;
            }
            let (dx, dz) = (o.p[0] - p[0], o.p[2] - p[2]);
            let ahead = dx * f[0] + dz * f[1];
            let off = dx * right[0] + dz * right[1];
            let gap = o.d.hw + 1.5;
            if ahead > 1.0 && ahead < 14.0 + cv.max(0.0) * 1.3 && off.abs() < gap {
                // 되도록 길 가운데 쪽으로 앞지른다
                let s = if off > -0.9 { -1.0 } else { 1.0 };
                let need = if s < 0.0 { off - gap } else { off + gap };
                if need.abs() > shift.abs() {
                    shift = need;
                }
                if ahead < 4.0 + o.d.hl + cv.max(0.0) * 0.35 {
                    let along = o.v[0] * f[0] + o.v[2] * f[1];
                    slow = slow.min(along.max(0.0) + 4.0);
                }
            }
        }
        let (dx, dz) = (target[0] - p[0], target[1] - p[2]);
        let ahead = dx * f[0] + dz * f[1];
        let off = dx * right[0] + dz * right[1] + shift * 1.3;
        let u = &mut t.units[k];
        u.around = (u.around - h).max(0.0);
        let off = if u.around > 0.0 && u.back <= 0.0 {
            off + u.side * 5.0
        } else {
            off
        };
        let l2 = (ahead * ahead + off * off).max(9.0);
        let c = &mut self.cars[i];
        let base = c.d.a + c.d.b;
        let lock = c.spec.lock * PI / 180.0;
        let mut want = atan2(2.0 * base * off, l2);
        if ahead < 0.0 {
            // 뒤에 있으면 크게 돌린다
            want = if off >= 0.0 { lock } else { -lock };
        }
        // 미끄러지면 되돌린다
        let slip = if cv > 5.0 { atan2(c.v_r, cv) } else { 0.0 };
        let k0 = clamp((want + slip * 0.7) / lock, -1.0, 1.0);
        let curve = (2.0 * off.abs() / l2).max(1e-4);
        let vt = vmax.min((8.5 / curve).sqrt().max(5.0)).min(bend).min(slow);
        let u = &mut t.units[k];
        if u.back > 0.0 {
            u.back -= h;
            c.gear = -1;
            c.thr = 0.55;
            c.brk = 0.0;
            c.steer += (-u.side * 0.8 - c.steer) * (h * 6.0).min(1.0);
            if u.back <= 0.0 {
                c.gear = 1;
            }
        } else {
            if c.gear < 1 {
                c.gear = 1;
            }
            c.steer += (k0 - c.steer) * (h * 9.0).min(1.0);
            let e = vt - cv;
            c.thr = clamp(e * 0.35, 0.0, 1.0);
            c.brk = clamp(-e * 0.22 - 0.1, 0.0, 1.0);
            if vt < 0.5 {
                (c.thr, c.brk) = (0.0, 0.8);
            }
            if cv.abs() < 0.9 && vt > 2.0 {
                u.stuck += h;
                if (u.stuck % 2.0) < h && u.stuck > 1.0 {
                    u.back = 1.3;
                    u.side = -u.side;
                    u.around = 3.0;
                }
            } else if cv > 4.0 {
                u.stuck = 0.0;
            }
        }
        c.boost = false;
        let foot = me.is_none();
        d < if foot { 5.5 } else { 10.5 } && (c.p[1] - at[1]).abs() < 3.0 && cv.abs() < 9.0
    }

    /// 수배가 풀리면 경찰차는 불을 끄고 보이지 않는 데서 사라진다.
    /// 서킷 앞에서 추격을 멈춘다.
    fn give_up(&mut self, t: &mut Police, h: f64) {
        self.dismiss(t);
        t.caught = 0.0;
        t.hidden = t.hidden.max(0.0) + h * 2.0;
        if t.hidden > EVADE[usize::from(t.level)] {
            t.level = 0;
            t.heat = 0.0;
            self.emit(EventKind::Evaded);
        }
    }

    fn dismiss(&mut self, t: &mut Police) {
        for k in 0..UNITS {
            if !t.units[k].on {
                continue;
            }
            let Some(i) = self.index_of(t.units[k].id) else {
                continue;
            };
            if self.own(t.units[k].id) || self.cars[i].driver != DriverKind::Ai {
                t.units[k].on = false;
                continue;
            }
            let c = &mut self.cars[i];
            (c.thr, c.brk) = (0.0, 0.5);
            c.steer *= 0.95;
            if self.tk % 25 == k as u64 && self.hidden(&self.eyes(), self.cars[i].p) {
                t.units[k].on = false;
                self.stow(i);
            }
        }
    }

    /// 검거된 사람을 경찰서 앞에 제 차와 함께 내보낸다.
    /// 새로 칠한 차는 알아보지 못한다.
    pub(crate) fn forgive(&mut self) {
        let Some(p) = self.police.as_mut().filter(|p| p.level > 0) else {
            return;
        };
        p.level = 0;
        p.heat = 0.0;
        p.hidden = 0.0;
        self.emit(EventKind::Evaded);
    }

    fn release(&mut self, t: &mut Police) {
        t.level = 0;
        t.heat = 0.0;
        t.hidden = 0.0;
        t.wall = 12.0;
        if let Some(p) = &mut self.purse {
            p.loot = 0;
            p.filling = None;
        }
        for k in 0..UNITS {
            if let Some(i) = self.index_of(t.units[k].id).filter(|_| t.units[k].on) {
                t.units[k].on = false;
                if !self.own(t.units[k].id) {
                    self.stow(i);
                }
            }
        }
        let s = t.who;
        let was = self.players[s].car;
        let me = self.players[s].me;
        let Some(i) = self.index_of(me) else { return };
        if let Some(j) = was.filter(|&id| id != me).and_then(|id| self.index_of(id)) {
            let c = &mut self.cars[j];
            c.driver = DriverKind::None;
            c.parked = true;
            (c.v, c.w, c.speed) = ([0.0; 3], [0.0; 3], 0.0);
        }
        let Some(city) = self.track.city.clone() else {
            return;
        };
        let front = city
            .venue(crate::city::venue::VenueKind::Police)
            .map_or([self.cars[i].p[0], self.cars[i].p[2]], |v| {
                v.world(0.0, v.half[1] + 22.0)
            });
        self.unhook(me);
        self.cars[i].repair();
        let y = city.street_level(front[0], front[1]).h;
        let r = roads();
        let (lane, at) = r.nearest([front[0], y, front[1]]);
        let (p, f) = r.lanes[lane].path.at(at);
        self.stand_at(i, p, f);
        let c = &mut self.cars[i];
        (c.v, c.w, c.speed) = ([0.0; 3], [0.0; 3], 0.0);
        c.parked = false;
        c.asleep = false;
        c.kin = false;
        c.driver = DriverKind::Human;
        let pl = &mut self.players[s];
        pl.car = Some(me);
        pl.mode = PlayerMode::Drive;
        pl.tr = None;
        pl.us = 0.0;
        if let Some(q) = &mut pl.ped {
            q.ped.state = PedState::Seat;
            q.sit = 1.0;
            q.ped.sit = true;
        }
        self.last = None;
        let tyre = self.cars[i].tyre;
        self.players[s].prof = self.profile(i, tyre);
    }
}
