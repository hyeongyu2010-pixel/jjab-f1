//! 차에 치여 날아가는 거리의 가벼운 물건.

use super::*;
use crate::city::furniture::Thing;

/// 치여서 제자리를 떠난 물건.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loose {
    /// `City::furniture`의 번호.
    pub item: usize,
    pub p: [f64; 3],
    pub yaw: f64,
    /// 넘어진 각도와 넘어지는 축의 방향.
    pub lean: f64,
    pub axis: f64,
    v: [f64; 3],
    spin: f64,
    turn: f64,
    /// 멈춘 뒤로는 셈하지 않는다.
    pub still: bool,
}

/// 이보다 많아지면 오래된 것부터 제자리로 돌아간다.
const MOST: usize = 60;

impl World {
    /// 차의 움직임은 바꾸지 않는다. 그래서 LAN에서는 컴퓨터마다 따로 셈한다.
    pub(crate) fn loose_tick(&mut self, h: f64) {
        let Some(city) = self.track.city.clone() else {
            return;
        };
        for i in 0..self.cars.len() {
            let c = &self.cars[i];
            if c.far || c.air != 0 || c.speed < 1.5 {
                continue;
            }
            let (p, v, speed) = (c.p, c.v, c.speed);
            let f = [v[0] / speed, v[2] / speed];
            for &k in city.light_at(p[0], p[2]) {
                let q = &city.furniture[k as usize];
                let (dx, dz) = (q.p[0] - p[0], q.p[2] - p[2]);
                let (along, side) = (dx * f[0] + dz * f[1], dx * f[1] - dz * f[0]);
                if along.abs() > c.d.hl + 0.35
                    || side.abs() > c.d.hw + 0.3
                    || (q.p[1] - p[1]).abs() > 1.6
                    || self.loose.iter().any(|l| l.item == k as usize)
                {
                    continue;
                }
                let r = |n: f64| crate::track::hash(f64::from(k) + n * 7.3) - 0.5;
                let heavy = if q.kind == Thing::Scooter || q.kind == Thing::Hydrant {
                    0.75
                } else {
                    1.05
                };
                let out = side * 1.4 + r(1.0) * 2.0;
                self.loose.push(Loose {
                    item: k as usize,
                    p: q.p,
                    yaw: q.yaw,
                    lean: 0.0,
                    axis: crate::jsmath::atan2(f[0], f[1]),
                    v: [
                        v[0] * heavy + f[1] * out,
                        1.4 + speed.min(40.0) * (0.09 + 0.06 * r(2.0)),
                        v[2] * heavy - f[0] * out,
                    ],
                    spin: 2.0 + speed.min(40.0) * 0.16,
                    turn: r(3.0) * 9.0,
                    still: false,
                });
            }
        }
        for l in self.loose.iter_mut().filter(|l| !l.still) {
            l.v[1] -= 9.81 * h;
            for q in 0..3 {
                l.p[q] += l.v[q] * h;
            }
            l.lean += l.spin * h;
            l.yaw += l.turn * h;
            let g = city.ground(l.p[0], l.p[2], l.p[1] + 0.5);
            if l.p[1] < g.h {
                l.p[1] = g.h;
                l.v[1] = if l.v[1] < -1.2 { -l.v[1] * 0.32 } else { 0.0 };
                let k = (1.0 - 3.6 * h).max(0.0);
                l.v[0] *= k;
                l.v[2] *= k;
                l.turn *= k;
                // 구르다가 옆으로 누워 멈춘다
                l.spin *= (1.0 - 5.0 * h).max(0.0);
                let quarter = std::f64::consts::FRAC_PI_2;
                let rest = ((l.lean / quarter - 1.0) / 2.0).round() * 2.0 * quarter + quarter;
                l.lean += (rest - l.lean) * (6.0 * h).min(1.0);
                if hypot(l.v[0], l.v[2]) < 0.12 && l.v[1] == 0.0 && (rest - l.lean).abs() < 0.03 {
                    l.still = true;
                }
            }
        }
        if self.loose.len() > MOST {
            self.loose.remove(0);
        }
    }
}
