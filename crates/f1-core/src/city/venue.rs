//! 안에 들어갈 수 있는 건물. 자유 주행의 도시에만 있다.
//!
//! 건물 좌표 `(x, z)`: 앞면은 `+z`이고 길을 본다. `x`는 격자의 `u` 방향이다.

use super::{heading, land, tower, unwarp, warp, Post, Wall, CURB};
use crate::jsmath::{cos, sin};
use crate::vehicles::VehicleId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VenueKind {
    Showroom,
    Bank,
    Police,
    Paint,
    /// 해온타워. 로비와 전망대가 있다.
    Tower,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Venue {
    pub kind: VenueKind,
    pub name: &'static str,
    /// 가운데 `(x, z)`.
    pub c: [f64; 2],
    /// 건물 `x` 축의 각도 (`atan2(dz, dx)`).
    pub ang: f64,
    pub half: [f64; 2],
    /// 바닥 높이와 천장까지의 높이.
    pub floor: f64,
    pub h: f64,
}

/// 건물을 그릴 준비가 되기 전에는 세우지 않는다.
pub(super) const READY: bool = true;

/// 은행 금고 앞벽의 `z`와 금고의 반 너비 (건물 좌표).
pub const VAULT_WALL: f64 = -8.6;
pub const VAULT_HALF: f64 = 4.0;

/// 앞마당의 경사로 길이.
pub const APRON: f64 = 5.0;

/// `(종류, 이름, u, v, 반 너비, 반 깊이, 높이)`. 앞면이 `v + 반 깊이`다.
const PLAN: [(VenueKind, &str, f64, f64, f64, f64, f64); 5] = [
    (
        VenueKind::Tower,
        "해온타워",
        620.0,
        -140.0,
        27.0,
        27.0,
        14.0,
    ),
    (
        VenueKind::Showroom,
        "모토 아델",
        74.0,
        323.0,
        23.0,
        17.0,
        6.4,
    ),
    (
        VenueKind::Bank,
        "해온물결은행",
        -78.0,
        326.0,
        16.0,
        14.0,
        6.0,
    ),
    (
        VenueKind::Police,
        "해온경찰서",
        222.0,
        326.0,
        17.0,
        14.0,
        9.0,
    ),
    (
        VenueKind::Paint,
        "컬러팩토리 도색",
        570.0,
        58.0,
        8.0,
        10.0,
        5.0,
    ),
];

/// 건물 둘레까지 비워 두는 격자 사각형 `[u0, v0, u1, v1]`.
pub(super) fn lots() -> impl Iterator<Item = [f64; 4]> {
    PLAN.iter()
        .filter(|_| READY)
        .map(|&(kind, _, u, v, hx, hz, _)| {
            let side = if kind == VenueKind::Showroom {
                12.0
            } else {
                4.0
            };
            [u - hx - side, v - hz - 3.0, u + hx + side, v + hz + 30.0]
        })
}

pub(super) fn venues() -> Vec<Venue> {
    PLAN.iter()
        .map(|&(kind, name, u, v, hx, hz, h)| {
            let c = warp(u, v);
            let mut q = Venue {
                kind,
                name,
                c,
                ang: heading(u, v),
                half: [hx, hz],
                floor: 0.0,
                h,
            };
            q.floor = f64::MIN;
            for i in 0..=8 {
                for j in 0..=8 {
                    let [x, z] = q.world(
                        hx * (f64::from(i) / 4.0 - 1.0),
                        hz * (f64::from(j) / 4.0 - 1.0),
                    );
                    q.floor = q.floor.max(land(x, z, unwarp(x, z)[1])[0]);
                }
            }
            q.floor += CURB + 0.03;
            q
        })
        .collect()
}

/// 부서지는 유리 한 장 (건물 좌표의 앞면).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pane {
    pub venue: usize,
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub y0: f64,
    pub y1: f64,
}

/// 매장에 세워 둔 차의 자리.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pad {
    pub venue: usize,
    pub kind: VehicleId,
    pub paint: [&'static str; 3],
    pub p: [f64; 3],
    pub f: [f64; 2],
    /// 건물 안인지.
    pub inside: bool,
}

/// 쇼룸 앞면에서 유리가 끊기는 자리. 세 번째와 네 번째 사이가 문이다.
const SPLIT: [f64; 9] = [-23.0, -17.6, -12.4, -9.6, -3.2, 3.4, 10.0, 16.5, 23.0];
pub const DOOR: usize = 2;

const CARS: [(VehicleId, [&str; 3], f64, f64, f64); 9] = [
    (
        VehicleId::Hk731,
        ["#c8102e", "#141618", "#e8e8e8"],
        0.0,
        6.0,
        0.35,
    ),
    (
        VehicleId::Nero,
        ["#f4c20d", "#141618", "#2a2c2f"],
        13.5,
        7.0,
        0.35,
    ),
    (
        VehicleId::Verm,
        ["#b3121d", "#1a1b1d", "#d8d8d8"],
        -17.5,
        6.5,
        0.35,
    ),
    (
        VehicleId::Hyper,
        ["#0e4f8a", "#101214", "#ffb52e"],
        6.8,
        -8.0,
        0.3,
    ),
    (
        VehicleId::Stella,
        ["#e8ecef", "#191b1e", "#c2281f"],
        -6.4,
        -8.0,
        0.3,
    ),
    (
        VehicleId::Silver,
        ["#9aa3aa", "#1a1c1f", "#d8dcdf"],
        -19.0,
        -8.5,
        0.3,
    ),
    (
        VehicleId::Sky,
        ["#0f7a5c", "#111315", "#e6e6e6"],
        19.0,
        -8.5,
        0.3,
    ),
    (
        VehicleId::Alpen,
        ["#1f3f94", "#15171a", "#dfe3e6"],
        29.0,
        9.0,
        0.2,
    ),
    (
        VehicleId::Volt,
        ["#e9ebec", "#1c1f22", "#39a0ff"],
        -29.0,
        9.0,
        0.2,
    ),
];

impl Venue {
    pub fn world(&self, x: f64, z: f64) -> [f64; 2] {
        let (s, c) = (sin(self.ang), cos(self.ang));
        [self.c[0] + x * c - z * s, self.c[1] + x * s + z * c]
    }

    pub fn local(&self, x: f64, z: f64) -> [f64; 2] {
        let (s, c) = (sin(self.ang), cos(self.ang));
        let (dx, dz) = (x - self.c[0], z - self.c[1]);
        [dx * c + dz * s, dz * c - dx * s]
    }

    /// 건물 좌표의 방향을 월드로.
    pub fn turn(&self, x: f64, z: f64) -> [f64; 2] {
        let (s, c) = (sin(self.ang), cos(self.ang));
        [x * c - z * s, x * s + z * c]
    }

    /// 벽에서 `pad`만큼 안쪽인지.
    pub fn inside(&self, x: f64, z: f64, pad: f64) -> bool {
        let q = self.local(x, z);
        q[0].abs() < self.half[0] - pad && q[1].abs() < self.half[1] - pad
    }

    /// 바닥이나 앞마당 위면 `(높이, dh/dx, dh/dz)`. `land`는 그 자리의 땅 높이.
    pub fn level(&self, x: f64, z: f64, land: f64) -> Option<[f64; 3]> {
        let q = self.local(x, z);
        // 매장 옆에 세운 차까지 평평하게 받친다
        let wide = self.half[0]
            + if self.kind == VenueKind::Showroom {
                9.0
            } else {
                0.4
            };
        let over = q[1] - self.half[1];
        if q[0].abs() > wide || q[1] < -self.half[1] - 0.4 || over > APRON {
            return None;
        }
        if q[0].abs() > self.half[0] + 0.4 && q[1] < 0.0 {
            return None;
        }
        if over <= 0.5 {
            return Some([self.floor, 0.0, 0.0]);
        }
        let f = (over - 0.5) / (APRON - 0.5);
        let k = (land - self.floor) / (APRON - 0.5);
        let d = self.turn(0.0, k);
        Some([self.floor + (land - self.floor) * f, d[0], d[1]])
    }

    /// 앞면의 문 `(가운데 x, 반 너비)`.
    pub fn door(&self) -> (f64, f64) {
        match self.kind {
            VenueKind::Showroom => (
                (SPLIT[DOOR] + SPLIT[DOOR + 1]) * 0.5,
                (SPLIT[DOOR + 1] - SPLIT[DOOR]) * 0.5,
            ),
            VenueKind::Paint => (0.0, 3.4),
            VenueKind::Tower => (0.0, tower::DOOR),
            _ => (0.0, 1.6),
        }
    }

    /// 단단한 벽과 기둥.
    pub(super) fn solids(&self) -> (Vec<Wall>, Vec<Post>) {
        if self.kind == VenueKind::Tower {
            return tower::solids(self);
        }
        let [hx, hz] = self.half;
        let (y0, y1) = (self.floor - 3.0, self.floor + self.h + 0.8);
        let wall = |a: [f64; 2], b: [f64; 2]| Wall {
            a: self.world(a[0], a[1]),
            b: self.world(b[0], b[1]),
            y0,
            y1,
        };
        let mut walls = vec![
            wall([-hx, -hz], [hx, -hz]),
            wall([-hx, -hz], [-hx, hz]),
            wall([hx, -hz], [hx, hz]),
        ];
        let (door, w) = self.door();
        if self.kind != VenueKind::Showroom {
            walls.push(wall([-hx, hz], [door - w, hz]));
            walls.push(wall([door + w, hz], [hx, hz]));
        }
        let post = |x: f64, z: f64, r: f64, top: f64| Post {
            p: self.world(x, z),
            r,
            y0,
            y1: self.floor + top,
        };
        let h = self.h;
        let mut posts: Vec<Post> = [[-hx, -hz], [hx, -hz], [-hx, hz], [hx, hz]]
            .iter()
            .map(|k| post(k[0], k[1], 0.3, h))
            .collect();
        match self.kind {
            VenueKind::Showroom => {
                for x in [-12.6, 12.6] {
                    posts.push(post(x, -2.0, 0.35, h));
                }
                // 안내 데스크
                for x in [-1.4, 0.0, 1.4] {
                    posts.push(post(x, -14.2, 0.75, 1.1));
                }
            }
            VenueKind::Bank => {
                walls.push(wall([-hx, -3.0], [-3.0, -3.0]));
                walls.push(wall([3.0, -3.0], [hx, -3.0]));
                for x in [-8.0, 8.0] {
                    posts.push(post(x, 5.0, 0.4, h));
                }
                // 금고의 앞벽과 옆벽, 열린 문, 돈 탁자
                let (z, w) = (VAULT_WALL, VAULT_HALF);
                for side in [-1.0, 1.0] {
                    walls.push(wall([side * hx, z], [side * 1.1, z]));
                    walls.push(wall([side * w, z], [side * w, -hz]));
                    walls.push(wall([side * 1.3, -12.05], [side * 1.3, -hz]));
                    posts.push(post(side * 2.9, -11.4, 0.6, 0.9));
                }
                walls.push(wall([-1.9, z + 0.3], [-4.2, z + 2.3]));
                walls.push(wall([-1.3, -12.05], [1.3, -12.05]));
                walls.push(wall([-w, -13.3], [w, -13.3]));
            }
            _ => {}
        }
        (walls, posts)
    }

    pub(super) fn panes(&self, venue: usize) -> Vec<Pane> {
        if self.kind != VenueKind::Showroom {
            return Vec::new();
        }
        (0..SPLIT.len() - 1)
            .filter(|&i| i != DOOR)
            .map(|i| Pane {
                venue,
                a: self.world(SPLIT[i], self.half[1]),
                b: self.world(SPLIT[i + 1], self.half[1]),
                y0: self.floor,
                y1: self.floor + self.h - 1.0,
            })
            .collect()
    }

    pub(super) fn pads(&self, venue: usize) -> Vec<Pad> {
        if self.kind != VenueKind::Showroom {
            return Vec::new();
        }
        CARS.iter()
            .map(|&(kind, paint, x, z, turn)| {
                let [px, pz] = self.world(x, z);
                Pad {
                    venue,
                    kind,
                    paint,
                    p: [px, self.floor, pz],
                    f: self.turn(sin(turn), cos(turn)),
                    inside: x.abs() < self.half[0],
                }
            })
            .collect()
    }
}
