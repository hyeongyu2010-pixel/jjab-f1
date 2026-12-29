//! 길가: 세워 둔 차의 자리와 버스 정류장.

use std::sync::{Arc, OnceLock};

use super::plan::{Zone, COLS, ROWS};
use super::roads::{street, DIRS};
use super::{open, warp, City};
use crate::jsmath::hypot;
use crate::track::hash;
use crate::vehicles::VehicleId;

/// 시내에서 보이는 차: 차종과 칠. 그림을 나눠 쓰도록 가짓수를 정해 둔다.
pub const CIVIL: [(VehicleId, [&str; 3]); 12] = [
    (VehicleId::Sedan, ["#e9ebec", "#22262b", "#8a9097"]),
    (VehicleId::Suv, ["#1b1e22", "#3a3f45", "#8a9097"]),
    (VehicleId::Volt, ["#8d9399", "#22262b", "#d6d9db"]),
    (VehicleId::Sedan, ["#23364f", "#1a1d21", "#9aa6b5"]),
    (VehicleId::Alpen, ["#7a1f22", "#1f2124", "#c9cdd1"]),
    (VehicleId::Sedan, ["#1b1e22", "#3a3f45", "#8a9097"]),
    (VehicleId::Suv, ["#e9ebec", "#22262b", "#8a9097"]),
    (VehicleId::Volt, ["#d8cfbd", "#3b352c", "#8a8172"]),
    (VehicleId::Sedan, ["#8d9399", "#22262b", "#d6d9db"]),
    (VehicleId::Silver, ["#5b6b5a", "#22262b", "#c9cdd1"]),
    (VehicleId::Sedan, ["#d9a21f", "#22262b", "#f0f0ee"]),
    (VehicleId::Alpen, ["#e9ebec", "#22262b", "#8a9097"]),
];

/// 차 한 대가 서는 자리.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    pub p: [f64; 3],
    /// 앞을 보는 방향 `(x, z)`.
    pub f: [f64; 2],
    /// [`CIVIL`]의 번호.
    pub look: usize,
}

/// 버스 정류장. 차도는 `f`의 왼쪽이다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop {
    pub p: [f64; 3],
    pub f: [f64; 2],
}

#[derive(Debug, Clone, Default)]
pub struct Kerb {
    pub slots: Vec<Slot>,
    pub stops: Vec<Stop>,
}

pub fn kerb() -> Arc<Kerb> {
    static KERB: OnceLock<Arc<Kerb>> = OnceLock::new();
    KERB.get_or_init(|| Arc::new(Kerb::new(&open()))).clone()
}

/// 자리 하나의 길이.
const BAY: f64 = 6.4;

impl Kerb {
    pub(super) fn new(c: &City) -> Kerb {
        let mut k = Kerb::default();
        for j in 0..ROWS.len() {
            for i in 0..COLS.len() {
                for axis in 0..2 {
                    let last = [i + 1 == COLS.len(), j + 1 == ROWS.len()][axis];
                    if !last && street(c, [i, j], axis) {
                        k.line(c, [i, j], axis);
                    }
                }
            }
        }
        k
    }

    fn line(&mut self, c: &City, n: [usize; 2], axis: usize) {
        let (a, b, cross) = if axis == 0 {
            (COLS[n[0]], COLS[n[0] + 1], ROWS[n[1]])
        } else {
            (ROWS[n[1]], ROWS[n[1] + 1], COLS[n[0]])
        };
        // 가운데를 층 도로에 내준 대로에는 세우지 않는다
        if cross.half > 14.0 {
            return;
        }
        let (s0, s1) = (a.at + a.half + 16.0, b.at - b.half - 16.0);
        let mid = (s0 + s1) * 0.5;
        for back in [false, true] {
            let d = DIRS[axis + if back { 2 } else { 0 }];
            let at = |s: f64, q: f64| {
                let [x, z] = if axis == 0 {
                    warp(s, cross.at + d[0] * q)
                } else {
                    warp(cross.at - d[1] * q, s)
                };
                [x, z]
            };
            let ahead = d[axis];
            let face = |s: f64, q: f64| {
                let (p, r) = (at(s, q), at(s + ahead, q));
                let l = hypot(r[0] - p[0], r[1] - p[1]);
                [(r[0] - p[0]) / l, (r[1] - p[1]) / l]
            };
            let zone = |s: f64| {
                let (u, v) = if axis == 0 {
                    (s, cross.at + d[0] * (cross.half + 6.0))
                } else {
                    (cross.at - d[1] * (cross.half + 6.0), s)
                };
                c.block_at(u, v).map(|b| c.blocks[b].zone)
            };
            let bus = !back && cross.half > 9.0 && s1 - s0 > 90.0;
            if bus {
                let q = cross.half + 2.4;
                let p = at(mid, q);
                if zone(mid).is_some() && c.strips_at(p[0], p[1], 4.0).next().is_none() {
                    self.stops.push(Stop {
                        p: [p[0], c.street_level(p[0], p[1]).h, p[1]],
                        f: face(mid, q),
                    });
                }
            }
            let q = cross.half - 1.3;
            for k in 0..((s1 - s0) / BAY) as usize {
                let s = s0 + (k as f64 + 0.5) * BAY;
                let key = (n[0] * 131 + n[1] * 977 + axis * 53 + usize::from(back) * 29) as f64
                    + k as f64 * 7.31;
                let full = match zone(s) {
                    Some(Zone::Tower | Zone::Flats) => 0.62,
                    Some(Zone::Shops) => 0.7,
                    Some(Zone::Houses | Zone::Park) => 0.52,
                    Some(_) => 0.35,
                    None => 0.0,
                };
                if hash(key) > full || bus && (s - mid).abs() < 13.0 {
                    continue;
                }
                let p = at(s, q);
                // 매장 앞은 차가 드나들도록 비운다
                let front = c.venues.iter().any(|v| {
                    let q = v.local(p[0], p[1]);
                    q[0].abs() < v.half[0] + 6.0 && q[1].abs() < v.half[1] + 14.0
                });
                let clear = !front
                    && c.strips_at(p[0], p[1], 2.5).next().is_none()
                    && c.posts_at(p[0], p[1])
                        .all(|o| hypot(o.p[0] - p[0], o.p[1] - p[1]) > o.r + 3.0);
                if clear {
                    // 가까이에 같은 차가 몰리지 않게 차례로 고른다
                    let look = (k * 5 + n[0] * 3 + n[1] * 7 + usize::from(back) * 6 + axis * 2)
                        % CIVIL.len();
                    self.slots.push(Slot {
                        p: [p[0], c.street_level(p[0], p[1]).h, p[1]],
                        f: face(s, q),
                        look,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::roads::roads;
    use super::super::Spot;
    use super::*;

    #[test]
    fn kerbside_cars_leave_the_lanes_free() {
        let (k, c, r) = (kerb(), open(), roads());
        println!("slots {} stops {}", k.slots.len(), k.stops.len());
        assert!(k.slots.len() > 1500 && k.stops.len() > 40);
        for s in &k.slots {
            assert_eq!(c.street_level(s.p[0], s.p[2]).spot, Spot::Road, "{s:?}");
        }
        for l in r.lanes.iter().filter(|l| l.strip.is_none()) {
            for p in l.path.pts.iter().step_by(3) {
                for s in &k.slots {
                    let (dx, dz) = (s.p[0] - p[0], s.p[2] - p[2]);
                    assert!(dx * dx + dz * dz > 1.95 * 1.95, "{s:?} {p:?}");
                }
            }
        }
    }
}
