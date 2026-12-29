//! 자유 주행 도시의 시내 차량. 플레이어 둘레에 정해진 수만 두고, 멀어지면 다시 쓴다.
//!
//! 평소에는 `kin`(정해진 자세로 움직이는 차)이고, 받히면 물리로 넘어갔다가 멀쩡하면
//! 제 차로로 돌아간다. 빼앗기면 플레이어의 차가 된다.

use super::*;
use crate::city::roads::{roads, Light, Roads};
use crate::city::traffic::{Agent, Body, Drive};
use crate::city::{unwarp, warp};
use crate::physics::TrackQuery;

/// 달리는 차의 수.
const MOVING: usize = 42;
/// 이보다 멀어지면 다른 곳에 다시 나타난다.
const FAR: f64 = 330.0;
/// 새로 나타나는 거리.
const NEAR: f64 = 120.0;

/// 해안로 남쪽 보도에 차를 세우는 줄 (`v`).
const KERBSIDE: f64 = 376.6;

const KINDS: [VehicleId; 14] = [
    VehicleId::Sedan,
    VehicleId::Suv,
    VehicleId::Sedan,
    VehicleId::Alpen,
    VehicleId::Volt,
    VehicleId::Sedan,
    VehicleId::Silver,
    VehicleId::Suv,
    VehicleId::Sedan,
    VehicleId::Hook,
    VehicleId::Volt,
    VehicleId::Sedan,
    VehicleId::Stella,
    VehicleId::Suv,
];

const PAINTS: [[&str; 3]; 8] = [
    ["#e9ebec", "#22262b", "#8a9097"],
    ["#1b1e22", "#3a3f45", "#8a9097"],
    ["#8d9399", "#22262b", "#d6d9db"],
    ["#23364f", "#1a1d21", "#9aa6b5"],
    ["#7a1f22", "#1f2124", "#c9cdd1"],
    ["#5b6b5a", "#22262b", "#c9cdd1"],
    ["#d8cfbd", "#3b352c", "#8a8172"],
    ["#d9a21f", "#22262b", "#f0f0ee"],
];

/// 지도에 찍은 목적지와 거기까지의 길.
#[derive(Debug, Clone, PartialEq)]
pub struct Guide {
    pub to: [f64; 2],
    pub route: Vec<[f64; 2]>,
    pub left: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Drive,
    /// 받힌 뒤 지난 시간.
    Hit(f64),
    /// 플레이어가 가져갔다.
    Taken,
}

#[derive(Debug, Clone)]
pub struct Traffic {
    pub drive: Drive,
    /// 운전자마다 차의 `id`.
    ids: Vec<usize>,
    state: Vec<State>,
    rng: Rng,
}

impl World {
    /// 신호등이 쓰는 시각.
    pub fn signal_time(&self) -> f64 {
        self.tk as f64 * TICK
    }

    /// 신호등: `(교차로 신호 자리, 지금 켜진 등)`.
    pub fn signals(&self) -> Option<(Arc<Roads>, f64)> {
        self.track.roam.then(|| (roads(), self.signal_time()))
    }

    pub(crate) fn start_traffic(&mut self) {
        let mut t = Traffic {
            drive: Drive::new(roads()),
            ids: Vec::new(),
            state: Vec::new(),
            rng: Rng::new((self.rng.clone().next_f64() * 4e9) as u32),
        };
        for k in 0..MOVING {
            let mut driver = Pilot::new("시민", 100 + k as u32);
            driver.team = k % people::TEAMS.len();
            let i = self.add_car(
                SpecPatch::EMPTY,
                TyreId::Medium,
                KINDS[k % KINDS.len()],
                Some(driver),
            );
            self.entries[i].livery = Some(PAINTS[(k * 5 + k / 8) % PAINTS.len()].map(String::from));
            let c = &mut self.cars[i];
            c.driver = DriverKind::Ai;
            c.kin = true;
            c.lit = true;
            // 자리를 얻을 때까지 보이지 않는 곳에 둔다
            c.p = [0.0, -500.0, 0.0];
            t.ids.push(c.id);
            t.state.push(State::Drive);
            let hl = c.d.hl;
            let rng = &mut t.rng;
            let mut a = t.drive.agent(0, 0.0, hl, &mut || rng.next_f64());
            a.on = false;
            t.drive.agents.push(a);
            self.spawn_agent(&mut t, k, 25.0);
        }
        self.traffic = Some(Box::new(t));
    }

    /// 사람이 보고 있는 자리들.
    fn eyes(&self) -> Vec<[f64; 3]> {
        self.players
            .iter()
            .filter_map(|p| match (p.car, &p.ped) {
                (Some(c), _) => self.car(c).map(|c| c.p),
                (None, Some(p)) => Some(p.ped.p),
                _ => None,
            })
            .collect()
    }

    /// `k`번 차를 플레이어에게서 `near` m 넘게 떨어진 차로에 다시 놓는다.
    fn spawn_agent(&mut self, t: &mut Traffic, k: usize, near: f64) -> bool {
        let Some(i) = self.index_of(t.ids[k]) else {
            return false;
        };
        let eyes = self.eyes();
        let away = |x: f64, z: f64| {
            eyes.iter()
                .map(|e| hypot(e[0] - x, e[2] - z))
                .fold(f64::MAX, f64::min)
        };
        let lanes: Vec<usize> = (0..t.drive.roads.lanes.len())
            .filter(|&l| {
                let pts = &t.drive.roads.lanes[l].path.pts;
                pts.iter().step_by(4).any(|p| away(p[0], p[2]) < FAR - 40.0)
            })
            .collect();
        if lanes.is_empty() {
            return false;
        }
        for _ in 0..40 {
            let lane =
                lanes[((t.rng.next_f64() * lanes.len() as f64) as usize).min(lanes.len() - 1)];
            let path = &t.drive.roads.lanes[lane].path;
            let s = t.rng.next_f64() * (path.len - 24.0).max(1.0);
            let (p, _) = path.at(s);
            let d = away(p[0], p[2]);
            let free = self
                .cars
                .iter()
                .all(|c| (c.p[1] - p[1]).abs() > 3.0 || hypot(c.p[0] - p[0], c.p[2] - p[2]) > 13.0);
            if d < near || d > FAR - 40.0 || !free {
                continue;
            }
            let hl = self.cars[i].d.hl;
            let rng = &mut t.rng;
            t.drive.agents[k] = t.drive.agent(lane, s, hl, &mut || rng.next_f64());
            t.state[k] = State::Drive;
            let c = &mut self.cars[i];
            c.repair();
            c.driver = DriverKind::Ai;
            c.kin = true;
            c.parked = false;
            c.asleep = false;
            c.lit = true;
            c.hit = 0.0;
            self.entries[i].out = false;
            self.pose_agent(&t.drive, k, i, 0.0);
            return true;
        }
        false
    }

    /// 운전자의 자리를 차에 옮긴다.
    fn pose_agent(&mut self, d: &Drive, k: usize, i: usize, h: f64) {
        let track = self.track.clone();
        let Some(city) = track.city.as_ref() else {
            return;
        };
        let a: &Agent = &d.agents[k];
        let (p, f) = d.pose(a);
        let g = city.ground(p[0], p[2], p[1]);
        let c = &mut self.cars[i];
        let l = 1.0 / (g.dx * g.dx + 1.0 + g.dz * g.dz).sqrt();
        let up = [-g.dx * l, l, -g.dz * l];
        let slope = g.dx * f[0] + g.dz * f[1];
        let m = 1.0 / (1.0 + slope * slope).sqrt();
        let fw = [f[0] * m, slope * m, f[1] * m];
        let right = crate::physics::cross(fw, up);
        // 조향각은 방향이 바뀌는 빠르기에서 구한다
        let turn = if h > 0.0 && a.v > 0.5 {
            let r = c.r;
            let side = fw[0] * r[0] + fw[1] * r[3] + fw[2] * r[6];
            side * (c.d.a + c.d.b) / (a.v * h)
        } else {
            0.0
        };
        let lock = c.spec.lock * std::f64::consts::PI / 180.0;
        c.steer += (clamp(turn / lock, -1.0, 1.0) - c.steer) * (h * 6.0).min(1.0);
        c.from_axes(right, up, fw.map(|v| -v));
        c.rotm();
        let hcg = c.hcg();
        c.p = [p[0] + up[0] * hcg, g.h + up[1] * hcg, p[2] + up[2] * hcg];
        c.v = fw.map(|v| v * a.v);
        c.w = [0.0; 3];
        (c.v_f, c.v_r, c.speed) = (a.v, 0.0, a.v);
        (c.hit, c.scrape, c.g_lat, c.g_lon) = (0.0, 0.0, 0.0, a.a / 9.81);
        c.thr = (a.a / 4.0).clamp(0.0, 1.0);
        c.brk = if a.a < -0.6 || a.v < 0.2 { 0.4 } else { 0.0 };
        let (rw, sag_f, sag_r) = (c.d.rw, c.sag_f, c.sag_r);
        for w in &mut c.wh {
            w.x = if w.front { sag_f } else { sag_r };
            w.fz = 3500.0;
            w.slip = 0.0;
            w.om = a.v / rw;
            w.rot += w.om * h;
        }
        TrackQuery::locate(&*track, c.p[0], c.p[2], c.p[1], c.loc.i, &mut c.loc);
        c.loc.h = g.h;
    }

    pub(crate) fn traffic_tick(&mut self, h: f64) {
        let Some(mut t) = self.traffic.take() else {
            return;
        };
        let eyes = self.eyes();
        let gap = |p: [f64; 3]| {
            eyes.iter()
                .map(|e| hypot(e[0] - p[0], e[2] - p[2]))
                .fold(f64::MAX, f64::min)
        };
        for k in 0..t.ids.len() {
            let Some(i) = self.index_of(t.ids[k]) else {
                continue;
            };
            let id = t.ids[k];
            let own = self.own(id);
            let last = self.last == Some(id);
            let c = &mut self.cars[i];
            let far = gap(c.p);
            if t.state[k] != State::Taken
                && (own || c.driver != DriverKind::Ai || c.rope.is_some() || c.towed || c.wait_tow)
            {
                t.state[k] = State::Taken;
                t.drive.agents[k].on = false;
                c.kin = false;
            }
            match t.state[k] {
                State::Drive => {
                    if c.hit > 0.3 {
                        t.state[k] = State::Hit(0.0);
                        t.drive.agents[k].on = false;
                        c.kin = false;
                    } else if far > FAR || !t.drive.agents[k].on {
                        self.spawn_agent(&mut t, k, NEAR);
                    }
                }
                State::Hit(s) => {
                    let s = if c.speed > 0.6 { 0.0 } else { s + h };
                    t.state[k] = State::Hit(s);
                    let bad = c.dead || c.damage > 0.55 || c.lost.contains(&true);
                    if s > 2.5 && !bad && c.r[4] > 0.85 {
                        self.rejoin(&mut t, k, i);
                    } else if far > 160.0 {
                        self.spawn_agent(&mut t, k, NEAR);
                    }
                }
                State::Taken => {
                    let free = !own && c.rope.is_none() && !c.towed && !c.wait_tow;
                    if free && !last && far > FAR && c.speed < 0.5 {
                        self.spawn_agent(&mut t, k, NEAR);
                    }
                }
            }
        }
        if self.tk % 5 == 0 {
            let mut bodies: Vec<Body> = Vec::with_capacity(self.cars.len() + 2);
            for c in &self.cars {
                let agent = t.ids.iter().position(|&id| id == c.id);
                if c.air != 0 {
                    continue;
                }
                bodies.push(Body {
                    p: c.p,
                    v: [c.v[0], c.v[2]],
                    f: [-c.r[2], -c.r[8]],
                    hl: c.d.hl,
                    hw: c.d.hw,
                    agent: agent.filter(|&k| t.drive.agents[k].on),
                });
            }
            for p in &self.players {
                if let (PlayerMode::Foot, Some(p)) = (p.mode, &p.ped) {
                    bodies.push(Body {
                        p: p.ped.p,
                        v: [p.ped.v[0], p.ped.v[2]],
                        f: [0.0, 1.0],
                        hl: 0.5,
                        hw: 0.5,
                        agent: None,
                    });
                }
            }
            let now = self.signal_time();
            t.drive.think(&bodies, now, h * 5.0);
        }
        let rng = &mut t.rng;
        t.drive.step(h, &mut || rng.next_f64());
        for k in 0..t.ids.len() {
            if let (true, Some(i)) = (t.drive.agents[k].on, self.index_of(t.ids[k])) {
                self.pose_agent(&t.drive, k, i, h);
            }
        }
        if self.tk % 125 == 0 {
            self.guide_tick();
        }
        // 멀리 달아난 운전자
        self.npcs.retain(|n| gap(n.ped.p) < 140.0);
        self.traffic = Some(t);
    }

    /// 받힌 차가 가까운 제 차로로 돌아간다.
    fn rejoin(&mut self, t: &mut Traffic, k: usize, i: usize) {
        let c = &self.cars[i];
        let a = &t.drive.agents[k];
        let path = t.drive.path(a);
        let mut best = (f64::MAX, 0.0);
        let mut s = (a.s - 14.0).max(0.0);
        while s < (a.s + 14.0).min(path.len) {
            let (p, f) = path.at(s);
            let d = hypot(p[0] - c.p[0], p[2] - c.p[2]);
            if -(c.r[2] * f[0] + c.r[8] * f[1]) > 0.75 && d < best.0 {
                best = (d, s);
            }
            s += 0.5;
        }
        if best.0 > 3.5 {
            return;
        }
        let (p, _) = path.at(best.1);
        let off = [c.p[0] - p[0], c.p[2] - p[2]];
        let a = &mut t.drive.agents[k];
        (a.s, a.off, a.v, a.a, a.on, a.wait) = (best.1, off, 0.0, 0.0, true, 0.0);
        t.state[k] = State::Drive;
        self.cars[i].kin = true;
    }

    /// 신호등 머리마다 지금 켜진 등. 그리는 쪽이 쓴다.
    pub fn light_at(&self, head: &crate::city::roads::Head) -> Light {
        roads().light(head.node, head.dir, self.signal_time())
    }

    /// 지도에서 목적지를 찍는다. 도시가 아니면 아무 일도 하지 않는다.
    pub fn guide_to(&mut self, x: f64, z: f64) {
        if self.track.roam {
            self.guide = Some(Guide {
                to: [x, z],
                route: Vec::new(),
                left: 0.0,
            });
            self.guide_tick();
        }
    }

    fn guide_tick(&mut self) {
        let Some(at) = self.eyes().first().copied() else {
            return;
        };
        let Some(g) = &mut self.guide else { return };
        let end = g.route.last().copied().unwrap_or(g.to);
        if hypot(end[0] - at[0], end[1] - at[2]) < 22.0 && !g.route.is_empty() {
            self.guide = None;
            self.msg("목적지에 도착했습니다");
            return;
        }
        g.route = roads().route(at, g.to);
        g.left = g
            .route
            .windows(2)
            .map(|w| hypot(w[1][0] - w[0][0], w[1][1] - w[0][1]))
            .sum();
    }

    /// 차를 가장 가까운 차로에 바로 세운다.
    pub(crate) fn put_on_road(&mut self, i: usize) {
        let r = roads();
        let at = self.cars[i].p.map(|v| if v.is_finite() { v } else { 0.0 });
        let (lane, s) = r.nearest([at[0], at[1].max(0.0), at[2]]);
        let (p, f) = r.lanes[lane].path.at(s);
        self.stand_at(i, p, f);
    }

    /// 차를 `p`의 땅 위에 `f`를 보게 세운다.
    fn stand_at(&mut self, i: usize, p: [f64; 3], f: [f64; 2]) {
        let track = self.track.clone();
        let Some(city) = track.city.as_ref() else {
            return;
        };
        let c = &mut self.cars[i];
        let g = city.ground(p[0], p[2], p[1]);
        let l = 1.0 / (g.dx * g.dx + 1.0 + g.dz * g.dz).sqrt();
        c.place(&*track, c.loc.i as f64, 0.0, 0.0);
        let up = [-g.dx * l, l, -g.dz * l];
        let slope = g.dx * f[0] + g.dz * f[1];
        let m = 1.0 / (1.0 + slope * slope).sqrt();
        let fw = [f[0] * m, slope * m, f[1] * m];
        let right = crate::physics::cross(fw, up);
        c.from_axes(right, up, fw.map(|v| -v));
        c.rotm();
        let h = c.hcg();
        c.p = [p[0] + up[0] * h, g.h + up[1] * h, p[2] + up[2] * h];
        let near = track.nearest_index(p[0], p[2]);
        c.loc.i = near;
        for w in &mut c.wh {
            w.om = 0.0;
            w.o.i = near;
        }
    }

    /// 플레이어의 차를 길가 차로에 세운다.
    pub(crate) fn park_players(&mut self) {
        let r = roads();
        let mine: Vec<usize> = self
            .players
            .iter()
            .filter_map(|p| p.car.and_then(|id| self.index_of(id)))
            .collect();
        let Some(&me) = mine.first() else { return };
        let (lane, s) = r.nearest(self.cars[me].p);
        for (k, &i) in mine.iter().enumerate() {
            let (p, f) = r.lanes[lane].path.at((s - 9.0 * k as f64).max(3.0));
            self.stand_at(i, p, f);
        }
    }

    /// 갈아탈 차들을 출발 자리 앞쪽의 해안 산책로에 비스듬히 세운다.
    /// 온라인에서도 모두 같은 자리다.
    pub(crate) fn park_spares(&mut self) {
        let t = self.track.clone();
        let Some(city) = t.city.as_ref() else { return };
        let u0 = unwarp(f64::from(t.px[0]), f64::from(t.pz[0]))[0];
        let mut slots = (3..90).filter_map(|k| {
            let u = u0 - f64::from(k) * 4.6;
            let [x, z] = warp(u, KERBSIDE);
            let [a, b] = warp(u - 0.5, KERBSIDE + 0.866);
            let l = hypot(a - x, b - z);
            let clear = city
                .posts_at(x, z)
                .all(|q| hypot(q.p[0] - x, q.p[1] - z) > 3.0 + q.r);
            clear.then(|| {
                let y = city.street_level(x, z).h;
                ([x, y, z], [(a - x) / l, (b - z) / l])
            })
        });
        for i in 0..self.cars.len() {
            if !self.cars[i].parked {
                continue;
            }
            if let Some((p, f)) = slots.next() {
                self.stand_at(i, p, f);
            }
        }
    }
}
