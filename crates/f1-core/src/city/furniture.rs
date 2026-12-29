//! 거리의 살림이 놓이는 자리. 자유 주행의 도시에만 있다.

use super::kerb::Stop;
use super::lots::{Building, Style};
use super::plan::Zone;
use super::{heading, unwarp, warp, City, Post, Wall};
use crate::jsmath::{atan2, cos, hypot, sin, Lcg};
use crate::track::hash;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Thing {
    Shelter,
    Planter,
    Hydrant,
    Bin,
    Cabinet,
    Easel,
    Cafe,
    Scooter,
}

impl Thing {
    /// 차에 치이면 날아가는지.
    pub fn light(self) -> bool {
        !matches!(self, Thing::Shelter | Thing::Planter | Thing::Cabinet)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Item {
    pub kind: Thing,
    pub p: [f64; 3],
    pub yaw: f64,
}

impl Item {
    /// 물건 좌표를 월드로.
    fn world(&self, x: f64, z: f64) -> [f64; 2] {
        let (s, c) = (sin(self.yaw), cos(self.yaw));
        [self.p[0] + x * c + z * s, self.p[2] - x * s + z * c]
    }

    /// 단단한 부분. 가벼운 물건에는 없다.
    pub(super) fn solids(&self, walls: &mut Vec<Wall>, posts: &mut Vec<Post>) {
        let y0 = self.p[1] - 0.5;
        let mut post = |x: f64, z: f64, r: f64, h: f64| {
            posts.push(Post {
                p: self.world(x, z),
                r,
                y0,
                y1: self.p[1] + h,
            });
        };
        match self.kind {
            Thing::Shelter => {
                walls.push(Wall {
                    a: self.world(-2.65, 0.6),
                    b: self.world(2.65, 0.6),
                    y0,
                    y1: self.p[1] + 2.6,
                });
                for x in [-2.65, 2.65] {
                    post(x, 0.6, 0.12, 2.6);
                }
                post(-3.4, -0.4, 0.08, 3.0);
            }
            Thing::Planter => {
                for x in [-0.55, 0.0, 0.55] {
                    post(x, 0.0, 0.31, 0.7);
                }
            }
            Thing::Cabinet => {
                post(-0.25, 0.0, 0.26, 1.3);
                post(0.25, 0.0, 0.26, 1.3);
                post(1.25, 0.0, 0.24, 1.2);
            }
            _ => {}
        }
    }
}

/// 벽 `i`(꼭짓점 `i`에서 `i + 1`까지)가 길에 닿았는지.
pub fn fronts(b: &Building, i: usize) -> bool {
    b.front[[2, 1, 3, 0][i]]
}

fn free(c: &City, x: f64, z: f64, pad: f64) -> bool {
    let built = c.venues.iter().any(|v| {
        let q = v.local(x, z);
        q[0].abs() < v.half[0] + pad + 1.0
            && q[1] > -v.half[1] - pad
            && q[1] < v.half[1] + 9.0 + pad
    });
    !built && c.strips_at(x, z, 1.5).next().is_none()
}

pub(super) fn place(c: &City, stops: &[Stop]) -> Vec<Item> {
    let mut out = Vec::new();
    for q in stops {
        // 등받이가 보행로 쪽으로 가게 연석에 붙인다
        let n = [-q.f[1], q.f[0]];
        out.push(Item {
            kind: Thing::Shelter,
            p: [q.p[0] - n[0] * 1.35, q.p[1], q.p[2] - n[1] * 1.35],
            yaw: atan2(n[0], n[1]),
        });
    }
    let mut put = |kind: Thing, x: f64, z: f64, yaw: f64, pad: f64| {
        if free(c, x, z, pad) {
            let p = [x, c.street_level(x, z).h, z];
            out.push(Item { kind, p, yaw });
        }
    };
    along_kerbs(c, stops, &mut put);
    by_shops(c, &mut put);
    out
}

type Put<'a> = &'a mut dyn FnMut(Thing, f64, f64, f64, f64);

fn along_kerbs(c: &City, stops: &[Stop], put: Put) {
    use std::f64::consts::{FRAC_PI_2, PI};
    use Thing::*;
    let mut rng = Lcg(0x57ee7);
    let by_stop = |x: f64, z: f64| stops.iter().any(|q| hypot(q.p[0] - x, q.p[2] - z) < 6.5);
    const BUSY: [(f64, Thing); 5] = [
        (0.34, Planter),
        (0.46, Bin),
        (0.54, Hydrant),
        (0.64, Cabinet),
        (0.8, Scooter),
    ];
    const CALM: [(f64, Thing); 5] = [
        (0.12, Bin),
        (0.22, Hydrant),
        (0.32, Cabinet),
        (0.44, Planter),
        (0.52, Scooter),
    ];
    for k in &c.blocks {
        let list = match k.zone {
            Zone::Tower | Zone::Shops | Zone::Plaza => &BUSY,
            Zone::Houses | Zone::Flats | Zone::Park => &CALM,
            _ => continue,
        };
        let sides = [
            (true, k.v0, 1.0, k.u0, k.u1, 0.0),
            (true, k.v1, -1.0, k.u0, k.u1, PI),
            (false, k.u0, 1.0, k.v0, k.v1, FRAC_PI_2),
            (false, k.u1, -1.0, k.v0, k.v1, -FRAC_PI_2),
        ];
        for (along, edge, into, a, e, turn) in sides {
            let mut t = a + 14.5 + 5.0 * rng.next_f64();
            while t < e - 14.0 {
                let r = rng.next_f64();
                let [u, v] = if along {
                    [t, edge + into * 0.72]
                } else {
                    [edge + into * 0.72, t]
                };
                t += 6.0 + 7.0 * rng.next_f64();
                let [x, z] = warp(u, v);
                let Some(&(_, kind)) = list.iter().find(|l| r < l.0) else {
                    continue;
                };
                if by_stop(x, z) {
                    continue;
                }
                let lean = if kind == Scooter { 1.2 } else { 0.0 };
                put(kind, x, z, turn - heading(u, v) + lean, 0.3);
            }
        }
    }
}

/// 가게 앞의 입간판과 탁자.
fn by_shops(c: &City, put: Put) {
    for q in &c.buildings {
        if !matches!(q.style, Style::Shop | Style::Podium) {
            continue;
        }
        for i in (0..4).filter(|&i| fronts(q, i)) {
            let (a, e) = (q.k[(i + 1) % 4], q.k[i]);
            let (dx, dz) = (e[0] - a[0], e[1] - a[1]);
            let w = hypot(dx, dz);
            let n = [-dz / w, dx / w];
            let count = (w / 11.0) as usize;
            for k in 0..count {
                let r = |j: usize| hash(f64::from(q.seed & 0xffff) + (i * 41 + k * 11 + j) as f64);
                let f = (k as f64 + 0.2 + 0.6 * r(0)) / count as f64;
                let (kind, d) = if r(1) < 0.3 {
                    (Thing::Easel, 0.62)
                } else if r(1) < 0.5 {
                    (Thing::Cafe, 0.98)
                } else {
                    continue;
                };
                let (x, z) = (a[0] + dx * f + n[0] * d, a[1] + dz * f + n[1] * d);
                put(kind, x, z, atan2(-dz, dx) + 0.3 * (r(2) - 0.5), 0.4);
            }
        }
    }
}

/// 해변의 큰 바퀴: 격자 좌표의 자리와 반지름.
pub const WHEEL: [f64; 2] = [-560.0, 512.0];
pub const WHEEL_R: f64 = 34.0;
/// 해온대교 주탑의 `u`와 상판 위의 높이.
pub const PYLONS: [f64; 2] = [1564.0, 1656.0];
pub const PYLON_H: f64 = 44.0;

/// 해온대교의 길 번호와 주탑이 서는 점의 번호.
pub fn pylons(c: &City) -> Option<(usize, [usize; 2])> {
    let k = c.strips.iter().position(|s| s.name == "해온대교")?;
    let s = &c.strips[k];
    let at = PYLONS.map(|u| {
        let d = |i: usize| (unwarp(s.p[i][0], s.p[i][2])[0] - u).abs();
        (0..s.len())
            .min_by(|&a, &b| d(a).total_cmp(&d(b)))
            .unwrap_or(0)
    });
    Some((k, at))
}

/// 큰 바퀴의 다리, 주탑, 로터리의 조형물.
pub(super) fn landmarks(c: &City, posts: &mut Vec<Post>) {
    let [u, v] = WHEEL;
    let [x, z] = warp(u, v);
    let y = super::land(x, z, v)[0];
    let (s, k) = (sin(heading(u, v)), cos(heading(u, v)));
    for a in [-1.0, 1.0] {
        for b in [-1.0, 1.0] {
            let (dx, dz) = (a * 15.0, b * 4.2);
            posts.push(Post {
                p: [x + dx * k - dz * s, z + dx * s + dz * k],
                r: 0.9,
                y0: y - 3.0,
                y1: y + 8.0,
            });
        }
    }
    if let Some((n, at)) = pylons(c) {
        for i in at {
            let t = &c.strips[n];
            for d in [-1.0, 1.0] {
                let p = t.side(i, d * (t.half + 1.6));
                posts.push(Post {
                    p: [p[0], p[2]],
                    r: 1.1,
                    y0: -5.0,
                    y1: p[1] + PYLON_H,
                });
            }
        }
    }
    for r in &c.outer.rounds {
        if r.r < 50.0 {
            let y = super::land(r.c[0], r.c[1], unwarp(r.c[0], r.c[1])[1])[0];
            posts.push(Post {
                p: r.c,
                r: 9.0,
                y0: y - 2.0,
                y1: y + 1.2,
            });
        }
    }
}
