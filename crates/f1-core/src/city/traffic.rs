//! 시내 차량의 운전: 차로를 따라가고, 앞차와 신호를 보고, 막히면 옆 차로로 비킨다.
//!
//! 여기서는 길 위의 점과 속도만 다룬다. 실제 [`crate::physics::Car`]에 옮기는 일은
//! `world/traffic.rs`가 한다.

use std::sync::Arc;

use super::roads::{Path, Roads, Turn};
use crate::jsmath::{exp, hypot};

/// 길을 막을 수 있는 것: 차나 사람.
#[derive(Debug, Clone, Copy)]
pub struct Body {
    pub p: [f64; 3],
    pub v: [f64; 2],
    /// 앞을 보는 방향.
    pub f: [f64; 2],
    pub hl: f64,
    pub hw: f64,
    /// 시내 차량이면 그 번호.
    pub agent: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct Agent {
    pub lane: usize,
    /// 교차로 안이면 지금 지나는 길.
    pub link: Option<usize>,
    /// 다음에 만나는 교차로에서 갈 길.
    pub next: usize,
    pub s: f64,
    pub v: f64,
    pub a: f64,
    pub hl: f64,
    /// 정상 속도에 곱하는 성격.
    pub pace: f64,
    /// 차로에서 벗어난 만큼 (월드). 차로를 바꾸거나 사고 뒤에 돌아올 때 줄어든다.
    pub off: [f64; 2],
    /// 막혀서 서 있는 시간 (신호 대기는 빼고).
    pub wait: f64,
    /// 지금 앞을 막는 것이 시내 차량이면 그 번호.
    blocker: Option<usize>,
    /// 다음 교차로의 길을 맡아 두었는지. 맡은 차만 들어간다.
    go: bool,
    /// 이 자동 운전이 차를 움직이는지.
    pub on: bool,
    /// 버스와 화물차: 큰길로만 다닌다.
    pub wide: bool,
    /// 서 있는 시간. 신호 대기도 센다.
    pub still: f64,
}

/// 앞을 내다보는 거리의 한도 (m).
const LOOK: f64 = 70.0;
/// 편한 가속과 감속 (m/s^2).
const ACC: f64 = 1.9;
const DEC: f64 = 2.6;

#[derive(Debug, Clone)]
pub struct Drive {
    pub roads: Arc<Roads>,
    pub agents: Vec<Agent>,
}

impl Agent {
    fn new(lane: usize, s: f64, hl: f64, next: usize) -> Agent {
        Agent {
            lane,
            link: None,
            next,
            s,
            v: 9.0,
            a: 0.0,
            hl,
            pace: 1.0,
            off: [0.0; 2],
            wait: 0.0,
            blocker: None,
            go: false,
            on: true,
            wide: false,
            still: 0.0,
        }
    }
}

impl Drive {
    pub fn new(roads: Arc<Roads>) -> Drive {
        Drive {
            roads,
            agents: Vec::new(),
        }
    }

    fn pick(&self, lane: usize, wide: bool, rnd: &mut dyn FnMut() -> f64) -> usize {
        let next = &self.roads.lanes[lane].next;
        // 직진을 세 배 자주 고른다
        let w = |k: usize| {
            let l = &self.roads.links[k];
            let narrow = wide && self.roads.lanes[l.to].limit < 12.0;
            let turn = if l.turn == Turn::Straight { 3.0 } else { 1.0 };
            turn * if narrow { 0.02 } else { 1.0 }
        };
        let mut at = rnd() * next.iter().map(|&k| w(k)).sum::<f64>();
        for &k in next {
            at -= w(k);
            if at <= 0.0 {
                return k;
            }
        }
        next[next.len() - 1]
    }

    /// `lane`의 `s`에서 달리는 차를 만든다.
    pub fn agent(&self, lane: usize, s: f64, hl: f64, rnd: &mut dyn FnMut() -> f64) -> Agent {
        let next = self.pick(lane, false, rnd);
        let mut a = Agent::new(lane, s, hl, next);
        a.pace = 0.88 + rnd() * 0.24;
        a
    }

    pub fn path(&self, a: &Agent) -> &Path {
        match a.link {
            Some(k) => &self.roads.links[k].path,
            None => &self.roads.lanes[a.lane].path,
        }
    }

    /// 앞으로 `d` m 간 자리.
    fn ahead(&self, a: &Agent, d: f64) -> Option<([f64; 3], [f64; 2])> {
        let r = &self.roads;
        let next = &r.links[a.next];
        let seq: [&Path; 3] = match a.link {
            None => [&r.lanes[a.lane].path, &next.path, &r.lanes[next.to].path],
            Some(k) => [&r.links[k].path, &r.lanes[r.links[k].to].path, &next.path],
        };
        let mut s = a.s + d;
        for p in seq {
            if s <= p.len {
                return Some(p.at(s));
            }
            s -= p.len;
        }
        None
    }

    /// 지금 자리와 달리는 방향.
    pub fn pose(&self, a: &Agent) -> ([f64; 3], [f64; 2]) {
        let (mut p, t) = self.path(a).at(a.s);
        p[0] += a.off[0];
        p[2] += a.off[1];
        // 옆으로 옮겨 가는 동안은 그쪽을 본다
        let f = [t[0] - a.off[0] / 9.0, t[1] - a.off[1] / 9.0];
        let l = hypot(f[0], f[1]).max(1e-6);
        (p, [f[0] / l, f[1] / l])
    }

    /// 가속을 다시 정한다. `t`는 신호의 시각, `h`는 지난번부터의 시간.
    pub fn think(&mut self, bodies: &[Body], t: f64, h: f64) {
        for i in 0..self.agents.len() {
            if !self.agents[i].on {
                continue;
            }
            self.agents[i].go = self.may_go(i, t);
            let (acc, blocker) = self.plan(i, bodies, t);
            let a = &mut self.agents[i];
            a.a += (acc - a.a).clamp(-30.0 * h, 6.0 * h);
            if acc < -4.0 {
                a.a = acc;
            }
            a.blocker = blocker.and_then(|b| b.agent);
            if a.v < 0.6 && blocker.is_some() {
                a.wait += h;
            } else if a.v > 2.0 {
                a.wait = 0.0;
            }
            let stuck = a.wait;
            if stuck > 5.0 && blocker.is_some_and(|b| b.agent.is_none()) {
                self.pass(i, bodies);
            }
        }
    }

    /// 앞을 막는 것까지의 거리, 속도, 그 물체.
    fn front(&self, i: usize, bodies: &[Body]) -> Option<(f64, f64, Body)> {
        let a = &self.agents[i];
        let reach = (a.v * a.v / 5.0 + a.v * 1.6 + 14.0).min(LOOK);
        let (here, _) = self.path(a).at(a.s);
        let near: Vec<&Body> = bodies
            .iter()
            .filter(|b| {
                b.agent != Some(i)
                    && (b.p[1] - here[1]).abs() < 4.0
                    && hypot(b.p[0] - here[0], b.p[2] - here[2]) < reach + 8.0
            })
            .collect();
        if near.is_empty() {
            return None;
        }
        let mut d = a.hl;
        while d < reach + a.hl {
            let (p, t) = self.ahead(a, d)?;
            for b in &near {
                let (dx, dz) = (p[0] - b.p[0], p[2] - b.p[2]);
                let along = dx * b.f[0] + dz * b.f[1];
                let side = dx * b.f[1] - dz * b.f[0];
                if along.abs() > b.hl + 0.6
                    || side.abs() > b.hw + 1.1
                    || (p[1] - b.p[1]).abs() > 2.5
                {
                    continue;
                }
                // 서로 기다리면 번호가 빠른 차가 먼저 빠져나간다
                if let Some(k) = b.agent {
                    let o = &self.agents[k];
                    if k > i && a.wait > 4.0 && o.on && o.blocker == Some(i) {
                        continue;
                    }
                }
                let v = b.v[0] * t[0] + b.v[1] * t[1];
                return Some((d - a.hl, v.max(0.0), **b));
            }
            d += 1.5;
        }
        None
    }

    fn plan(&self, i: usize, bodies: &[Body], t: f64) -> (f64, Option<Body>) {
        let a = &self.agents[i];
        let r = &self.roads;
        let limit = match a.link {
            Some(k) => r.links[k].limit,
            None => r.lanes[a.lane].limit,
        } * a.pace;
        let left = self.path(a).len - a.s;
        // 다음 길이 느리면 미리 줄인다
        let after = match a.link {
            Some(k) => r.lanes[r.links[k].to].limit,
            None => r.links[a.next].limit,
        } * a.pace;
        let v0 = limit.min((after * after + 2.0 * 1.8 * left.max(0.0)).sqrt());
        let free = if a.v > v0 {
            -(a.v - v0).min(3.0) * 1.4
        } else {
            ACC * (1.0 - (a.v / v0).powi(4))
        };
        let follow = |gap: f64, v: f64, still: f64| {
            let want = still + a.v * 1.15 + a.v * (a.v - v) / (2.0 * (ACC * DEC).sqrt());
            let q = want.max(still) / gap.max(0.15);
            ACC * (1.0 - (a.v / v0.max(1.0)).powi(4) - q * q)
        };
        let mut acc = free;
        let mut block = None;
        if let Some((gap, v, b)) = self.front(i, bodies) {
            let q = follow(gap, v, 2.2);
            if q < acc {
                acc = q;
                block = Some(b);
            }
        }
        if a.link.is_none() {
            let gap = left - Roads::STOP - a.hl;
            let held = r.held(&r.links[a.next], t).is_some();
            if !a.go && (held || gap < Self::window(a)) {
                // 정지선을 이미 넘었으면 교차로 앞에서 선다
                let q = if gap > -1.5 {
                    follow(gap + 0.8, 0.0, 0.8)
                } else {
                    follow(left - a.hl, 0.0, 0.5)
                };
                if q < acc {
                    acc = q;
                    block = None;
                }
            }
        }
        (acc.max(-9.0), block)
    }

    /// 정지선까지 이만큼 남으면 들어갈지를 정한다.
    fn window(a: &Agent) -> f64 {
        a.v * a.v / 4.4 + a.v * 0.6 + 6.0
    }

    /// 다음 교차로에 들어가도 되는지. 신호, 앞차, 나갈 자리, 만나는 길을 본다.
    fn may_go(&self, i: usize, t: f64) -> bool {
        let a = &self.agents[i];
        if a.link.is_some() {
            return false;
        }
        let r = &self.roads;
        let l = &r.links[a.next];
        let left = r.lanes[a.lane].path.len - a.s;
        let gap = left - Roads::STOP - a.hl;
        let held = r.held(l, t);
        if a.go {
            // 무리 없이 설 수 있을 때만 되돌린다
            let stops = |room: f64, dec: f64| a.v * a.v < 2.0 * dec * room.max(0.0);
            return match held {
                None => true,
                Some(true) => !stops(gap, 3.4),
                Some(false) => !stops(gap, 3.4) && !stops(left - a.hl - 0.5, 4.0),
            };
        }
        if held.is_some() || gap > Self::window(a) {
            return false;
        }
        let others = || {
            let on = |&(k, o): &(usize, &Agent)| k != i && o.on;
            self.agents.iter().enumerate().filter(on).map(|(_, o)| o)
        };
        let behind = others().any(|o| o.link.is_none() && o.lane == a.lane && o.s > a.s && !o.go);
        if behind || self.full(i, l.to) {
            return false;
        }
        !l.cross.iter().any(|&(k, clear)| {
            others().any(|o| match o.link {
                // 나 때문에 길 가운데 선 차는 내가 비켜야 움직인다
                Some(at) => {
                    at == k && o.s - o.hl < clear && !(o.blocker == Some(i) && o.wait > 4.0)
                }
                // 막혀 서 있는 차는 길을 맡아 두지 못한다
                None => o.go && o.next == k && o.wait < 4.0,
            })
        })
    }

    /// `lane` 입구에 이 차가 설 자리가 없는지. 먼저 그리로 가는 차들의 몫을 뺀다.
    fn full(&self, i: usize, lane: usize) -> bool {
        let size = |o: &Agent| o.hl * 2.0 + 3.0;
        let mut need = size(&self.agents[i]);
        let mut room = f64::MAX;
        for (k, o) in self.agents.iter().enumerate() {
            if k == i || !o.on {
                continue;
            }
            match o.link {
                None if o.lane == lane && o.v < 2.5 => room = room.min(o.s - o.hl),
                None if o.go && self.roads.links[o.next].to == lane => need += size(o),
                Some(at) if self.roads.links[at].to == lane => need += size(o),
                _ => {}
            }
        }
        room < need
    }

    /// 멈춘 것을 피해 옆 차로로 옮긴다.
    fn pass(&mut self, i: usize, bodies: &[Body]) {
        let a = &self.agents[i];
        if a.link.is_some() {
            return;
        }
        let l = &self.roads.lanes[a.lane];
        let to = (0..self.roads.lanes.len()).find(|&k| {
            let m = &self.roads.lanes[k];
            let near = (m.q - l.q).abs();
            (m.from, m.to, m.out, m.strip) == (l.from, l.to, l.out, l.strip)
                && near > 0.5
                && near < 5.0
                && {
                    let s = a.s * m.path.len / l.path.len;
                    let (p, t) = m.path.at(s);
                    bodies.iter().all(|b| {
                        let (dx, dz) = (b.p[0] - p[0], b.p[2] - p[2]);
                        let along = dx * t[0] + dz * t[1];
                        let side = dx * t[1] - dz * t[0];
                        b.agent == Some(i)
                            || (b.p[1] - p[1]).abs() > 3.0
                            || side.abs() > b.hw + 1.4
                            || along > 14.0 + b.hl
                            || along < -12.0 - b.hl
                    })
                }
        });
        let Some(k) = to else { return };
        let (p, _) = self.pose(a);
        let s = a.s * self.roads.lanes[k].path.len / l.path.len;
        let (q, _) = self.roads.lanes[k].path.at(s);
        let next = self.roads.lanes[k].next[0];
        let a = &mut self.agents[i];
        a.lane = k;
        a.s = s;
        a.next = next;
        a.go = false;
        a.off = [p[0] - q[0], p[2] - q[2]];
        a.wait = 0.0;
    }

    /// `h`초만큼 움직인다.
    pub fn step(&mut self, h: f64, rnd: &mut dyn FnMut() -> f64) {
        for i in 0..self.agents.len() {
            if !self.agents[i].on {
                continue;
            }
            let a = &mut self.agents[i];
            a.v = (a.v + a.a * h).max(0.0);
            a.s += a.v * h;
            a.still = if a.v < 0.3 { a.still + h } else { 0.0 };
            let fade = exp(-a.v * h / 7.0);
            a.off = a.off.map(|v| v * fade);
            let len = self.path(&self.agents[i]).len;
            let a = &self.agents[i];
            if a.s < len {
                continue;
            }
            let over = a.s - len;
            let (lane, link, next) = match a.link {
                None => {
                    let to = self.roads.links[a.next].to;
                    (a.lane, Some(a.next), self.pick(to, a.wide, rnd))
                }
                Some(k) => (self.roads.links[k].to, None, a.next),
            };
            let a = &mut self.agents[i];
            (a.lane, a.link, a.next, a.s) = (lane, link, next, over);
            a.go = false;
        }
    }

    pub fn body(&self, i: usize, hw: f64) -> Body {
        let a = &self.agents[i];
        let (p, f) = self.pose(a);
        Body {
            p,
            v: [f[0] * a.v, f[1] * a.v],
            f,
            hl: a.hl,
            hw,
            agent: Some(i),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::roads::{roads, Light};
    use super::*;
    use crate::world::Rng;

    /// 차 `n`대를 `minutes`분 돌리고 `(신호 위반, 겹침, 가장 오래 선 시간, 평균 속도)`.
    fn run(n: usize, minutes: usize) -> (usize, usize, f64, f64) {
        let mut g = Rng::new(7);
        let mut rnd = move || g.next_f64();
        let mut d = Drive::new(roads());
        let lanes = d.roads.lanes.len();
        while d.agents.len() < n {
            let lane = (rnd() * lanes as f64) as usize % lanes;
            let s = rnd() * d.roads.lanes[lane].path.len * 0.8;
            let a = d.agent(lane, s, 2.3, &mut rnd);
            let (p, _) = d.pose(&a);
            let free = d.agents.iter().all(|o| {
                let (q, _) = d.pose(o);
                hypot(p[0] - q[0], p[2] - q[2]) > 12.0
            });
            if free {
                d.agents.push(a);
            }
        }
        let h = 0.04;
        let (mut ran, mut hits, mut worst, mut sum) = (0, 0, 0.0_f64, 0.0);
        let mut still = vec![0.0; n];
        let steps = minutes * 60 * 25;
        for k in 0..steps {
            let t = k as f64 * h;
            let bodies: Vec<Body> = (0..n).map(|i| d.body(i, 0.95)).collect();
            d.think(&bodies, t, h);
            let before: Vec<bool> = d.agents.iter().map(|a| a.link.is_some()).collect();
            d.step(h, &mut rnd);
            for i in 0..n {
                let a = &d.agents[i];
                sum += a.v;
                still[i] = if a.v < 0.3 { still[i] + h } else { 0.0 };
                worst = worst.max(still[i]);
                if let (Some(l), false) = (a.link, before[i]) {
                    let l = &d.roads.links[l];
                    let dir = d.roads.lanes[l.from].into;
                    // 정지선을 지난 뒤 상자까지 가는 사이에 바뀐 것은 뺀다
                    let red =
                        (0..4).all(|q| d.roads.light(l.node, dir, t - f64::from(q)) == Light::Red);
                    ran += usize::from(d.roads.signalled(l.node) && red);
                }
            }
            if k % 25 == 0 {
                for i in 0..n {
                    for j in 0..i {
                        let (a, b) = (&bodies[i], &bodies[j]);
                        let far = hypot(a.p[0] - b.p[0], a.p[2] - b.p[2]);
                        hits += usize::from(far < 1.8 && (a.p[1] - b.p[1]).abs() < 2.0);
                    }
                }
            }
        }
        (ran, hits, worst, sum / (steps * n) as f64)
    }

    #[test]
    fn traffic_obeys_lights_and_keeps_moving() {
        let r = run(260, 12);
        println!(
            "ran {} overlaps {} longest stop {:.0} s mean {:.1} m/s",
            r.0, r.1, r.2, r.3
        );
        assert_eq!(r.0, 0);
        assert!(r.1 < 20, "{}", r.1);
        assert!(r.2 < 170.0, "{}", r.2);
        assert!(r.3 > 4.0, "{}", r.3);
    }
}
