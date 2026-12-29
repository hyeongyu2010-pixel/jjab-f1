//! 해온타워: 로비, 승강기, 전망대. 자리와 바닥은 [`Venue`]가 맡는다.

use super::venue::{Venue, VenueKind, VAULT_HALF, VAULT_WALL};
use super::{City, Post, Wall};
use crate::jsmath::{cos, hypot, sin};

/// 꼭대기와 전망대 바닥의 높이 (로비에서 잰 값).
pub const TOP: f64 = 555.0;
pub const DECK: f64 = 498.0;
/// 전망대의 층고.
pub const DECK_H: f64 = 5.0;
/// 가운데 승강기 통의 반 너비.
pub const CORE: f64 = 4.2;
/// 문의 반 너비.
pub const DOOR: f64 = 2.6;
/// 승강기 칸의 가운데 `z`와 반 너비.
pub const CABIN: f64 = 2.3;
pub const CABIN_HALF: f64 = 1.6;
/// 카메라가 유리 밖으로 나가도 되는 거리.
const OUT: f64 = 4.0;
/// 층수.
pub const FLOORS: f64 = 123.0;
/// 둘레를 나눈 수.
pub const SIDES: usize = 32;

/// 높이 `y`에서 몸통의 반 너비.
pub fn half(y: f64) -> f64 {
    let t = (y / TOP).clamp(0.0, 1.0);
    27.0 - 15.5 * t * (0.55 + 0.45 * t)
}

/// 둘레의 `k`번째 점 (건물 좌표). 모서리가 둥근 사각형이고 `0`과 `1` 사이가 앞면 가운데다.
pub fn rim(k: usize, w: f64) -> [f64; 2] {
    let a = std::f64::consts::FRAC_PI_2 + (k as f64 - 0.5) / SIDES as f64 * std::f64::consts::TAU;
    let (s, c) = (sin(a), cos(a));
    let r = (s.powi(4) + c.powi(4)).sqrt().sqrt();
    [w * c / r, w * s / r]
}

pub(super) fn solids(v: &Venue) -> (Vec<Wall>, Vec<Post>) {
    let mut walls = Vec::new();
    let mut wall = |a: [f64; 2], b: [f64; 2], y0: f64, y1: f64| {
        walls.push(Wall {
            a: v.world(a[0], a[1]),
            b: v.world(b[0], b[1]),
            y0: v.floor + y0,
            y1: v.floor + y1,
        });
    };
    let (low, high) = (half(4.0) - 0.4, half(DECK) - 0.5);
    for k in 0..SIDES {
        wall(
            rim(k, high),
            rim((k + 1) % SIDES, high),
            DECK - 2.0,
            DECK + 12.0,
        );
        let (a, b) = (rim(k, low), rim((k + 1) % SIDES, low));
        if k == 0 {
            // 앞면 가운데에 문이 있다
            let z = a[1];
            let side = if a[0] < b[0] { 1.0 } else { -1.0 };
            wall(a, [-side * DOOR, z], -3.0, DECK - 2.0);
            wall([side * DOOR, z], b, -3.0, DECK - 2.0);
            wall(a, b, 4.5, DECK - 2.0);
        } else {
            wall(a, b, -3.0, DECK - 2.0);
        }
    }
    let q = [[-CORE, -CORE], [CORE, -CORE], [CORE, CORE], [-CORE, CORE]];
    for k in 0..4 {
        wall(q[k], q[(k + 1) % 4], -3.0, DECK + 12.0);
    }
    let post = |x: f64, z: f64, r: f64, top: f64| Post {
        p: v.world(x, z),
        r,
        y0: v.floor - 3.0,
        y1: v.floor + top,
    };
    let mut posts: Vec<Post> = (-3..=3)
        .map(|k| post(f64::from(k) * 1.5, low + 2.6, 0.16, 0.9))
        .collect();
    // 안내대
    posts.extend([-1.5, 0.0, 1.5].map(|x| post(-12.0 + x, 10.0, 0.8, 1.1)));
    (walls, posts)
}

impl City {
    pub fn tower(&self) -> Option<&Venue> {
        self.venue(VenueKind::Tower)
    }

    /// 전망대 바닥이면 그 높이.
    pub(super) fn deck(&self, x: f64, z: f64) -> Option<f64> {
        let v = self.tower()?;
        let q = v.local(x, z);
        (q[0].abs().max(q[1].abs()) < half(DECK)).then_some(v.floor + DECK)
    }

    /// 실내의 `at`을 보는 카메라의 자리를 벽 안으로 옮긴다. `lift`면 승강기 안이다.
    pub fn indoors(&self, at: [f64; 3], eye: [f64; 3], lift: bool) -> Option<[f64; 3]> {
        if let Some(v) = self.tower() {
            let q = v.local(at[0], at[2]);
            let e = v.local(eye[0], eye[2]);
            let y = at[1] - v.floor;
            let put = |x: f64, z: f64, y0: f64, y1: f64| {
                let p = v.world(x, z);
                Some([p[0], eye[1].clamp(v.floor + y0, v.floor + y1), p[1]])
            };
            if lift {
                let k = CABIN_HALF - 0.25;
                return put(
                    e[0].clamp(-k, k),
                    e[1].clamp(CABIN - k, CABIN + k),
                    y - 1.2,
                    y + 1.1,
                );
            }
            let deck = y > DECK - 3.0;
            let w = if deck { half(DECK) } else { half(4.0) };
            let inside = q[0].abs().max(q[1].abs()) < w + 0.5;
            if inside && (deck || y < v.h) && y > -1.0 {
                let (y0, y1) = if deck {
                    (DECK + 0.2, DECK + DECK_H - 0.3)
                } else {
                    (0.2, v.h - 0.4)
                };
                let r = (e[0].powi(4) + e[1].powi(4)).sqrt().sqrt();
                let k = if r > w + OUT { (w + OUT) / r } else { 1.0 };
                let mut e = [e[0] * k, e[1] * k];
                // 승강기 통 속으로 들어가지 않는다
                let c = CORE + 0.3;
                if e[0].abs() < c && e[1].abs() < c {
                    let k = c / e[0].abs().max(e[1].abs()).max(0.1);
                    e = [e[0] * k, e[1] * k];
                }
                return put(e[0], e[1], y0, y1);
            }
        }
        let v = self.venue_at(at[0], at[2], at[1])?;
        if v.kind == VenueKind::Tower {
            return None;
        }
        let q = v.local(eye[0], eye[2]);
        let (hx, hz) = (v.half[0] - 0.4, v.half[1] - 0.4);
        let to = v.local(at[0], at[2]);
        let mut q = q;
        if v.kind != VenueKind::Showroom && to[1] < hz && q[1] > hz {
            // 문으로 들여다볼 수 없으면 앞벽 안쪽에 선다
            let (door, w) = v.door();
            let x = to[0] + (q[0] - to[0]) * (hz - to[1]) / (q[1] - to[1]);
            if (x - door).abs() > w - 0.5 || (q[0] - door).abs() > w - 0.35 {
                q = [x, hz];
            }
        }
        if v.kind == VenueKind::Bank {
            // 금고 안에서는 금고 벽 사이에, 밖에서는 금고 앞벽 밖에 머문다
            let vault = to[1] < VAULT_WALL && to[0].abs() < VAULT_HALF;
            let (wide, z0, z1) = if vault {
                (VAULT_HALF - 0.3, -hz, VAULT_WALL - 0.5)
            } else {
                (hx, VAULT_WALL + 0.35, f64::MAX)
            };
            let p = v.world(q[0].clamp(-wide, wide), q[1].clamp(z0, z1));
            let top = if vault { 3.2 } else { v.h - 0.4 };
            return Some([p[0], eye[1].clamp(v.floor + 0.2, v.floor + top), p[1]]);
        }
        let p = v.world(q[0].clamp(-hx, hx), q[1].max(-hz));
        Some([p[0], eye[1].min(v.floor + v.h - 0.3), p[1]])
    }
}

/// 승강기 문 앞의 자리 (건물 좌표).
pub fn door_at() -> [f64; 2] {
    [0.0, CORE + 1.3]
}

/// 걷는 사람이 승강기 앞에 섰는지. 전망대면 `Some(true)`.
pub fn at_lift(v: &Venue, p: [f64; 3]) -> Option<bool> {
    let q = v.local(p[0], p[2]);
    let d = door_at();
    if hypot(q[0] - d[0], q[1] - d[1]) > 2.2 {
        return None;
    }
    let y = p[1] - v.floor;
    if y.abs() < 1.5 {
        Some(false)
    } else if (y - DECK).abs() < 1.5 {
        Some(true)
    } else {
        None
    }
}
