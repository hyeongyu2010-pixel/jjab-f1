//! 도시의 벽과 기둥에 부딪히기. 서킷의 방호벽을 대신한다.

use super::City;
use crate::jsmath::hypot;
use crate::physics::Car;

/// 점에서 선분까지의 거리와 가장 가까운 점.
pub(super) fn to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> (f64, [f64; 2]) {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let l = (dx * dx + dz * dz).max(1e-9);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / l).clamp(0.0, 1.0);
    let q = [a[0] + dx * t, a[1] + dz * t];
    (hypot(p[0] - q[0], p[1] - q[1]), q)
}

impl City {
    /// 차를 벽과 기둥 밖으로 밀어낸다.
    pub(crate) fn push_car(&self, c: &mut Car, rnd: &mut dyn FnMut() -> f64) {
        let d = c.d;
        let (y0, y1) = (c.p[1] - 0.1, c.p[1] + 0.6);
        for &[lx, lz] in &d.hull {
            let at = |c: &Car| {
                [
                    c.p[0] + c.r[0] * lx + c.r[2] * lz,
                    c.p[2] + c.r[6] * lx + c.r[8] * lz,
                ]
            };
            let start = at(c);
            for w in self.walls_at(start[0], start[1]) {
                if w.y0 > y1 || w.y1 < y0 {
                    continue;
                }
                let q = at(c);
                let (dx, dz) = (w.b[0] - w.a[0], w.b[1] - w.a[1]);
                let l = hypot(dx, dz).max(1e-6);
                let n = [-dz / l, dx / l];
                let off = |p: [f64; 2]| (p[0] - w.a[0]) * n[0] + (p[1] - w.a[1]) * n[1];
                let (inner, outer) = (off([c.p[0], c.p[2]]), off(q));
                if inner * outer >= 0.0 || outer.abs() > 3.0 {
                    continue;
                }
                // 차 가운데에서 모서리로 가는 선이 벽을 지나는 자리
                let f = inner / (inner - outer);
                let x = c.p[0] + (q[0] - c.p[0]) * f - w.a[0];
                let z = c.p[2] + (q[1] - c.p[2]) * f - w.a[1];
                let t = (x * dx + z * dz) / l;
                if t < 0.0 || t > l {
                    continue;
                }
                let sg = if inner > 0.0 { 1.0 } else { -1.0 };
                let pen = outer.abs();
                let (nx, nz) = (n[0] * sg, n[1] * sg);
                c.p[0] += nx * pen;
                c.p[2] += nz * pen;
                let (rx, rz) = (q[0] - c.p[0], q[1] - c.p[2]);
                c.impulse(rx, rz, nx, nz, 0.18, 0.28, rnd);
            }
        }
        for q in self.posts_at(c.p[0], c.p[2]) {
            if q.y0 > y1 || q.y1 < y0 {
                continue;
            }
            // 차 좌표에서 본 기둥
            let (dx, dz) = (q.p[0] - c.p[0], q.p[1] - c.p[2]);
            let lx = c.r[0] * dx + c.r[6] * dz;
            let lz = c.r[2] * dx + c.r[8] * dz;
            let (bx, bz) = (lx.clamp(-d.hw, d.hw), lz.clamp(-d.hl, d.hl));
            let (ex, ez) = (lx - bx, lz - bz);
            let far = hypot(ex, ez);
            if far >= q.r {
                continue;
            }
            // 기둥에서 차로 향하는 방향과 파고든 깊이
            let (nx, nz, pen) = if far > 1e-6 {
                (-ex / far, -ez / far, q.r - far)
            } else if d.hw - lx.abs() < d.hl - lz.abs() {
                (
                    if lx > 0.0 { -1.0 } else { 1.0 },
                    0.0,
                    d.hw - lx.abs() + q.r,
                )
            } else {
                (
                    0.0,
                    if lz > 0.0 { -1.0 } else { 1.0 },
                    d.hl - lz.abs() + q.r,
                )
            };
            let wx = c.r[0] * nx + c.r[2] * nz;
            let wz = c.r[6] * nx + c.r[8] * nz;
            let rx = c.r[0] * bx + c.r[2] * bz;
            let rz = c.r[6] * bx + c.r[8] * bz;
            c.p[0] += wx * pen;
            c.p[2] += wz * pen;
            c.impulse(rx, rz, wx, wz, 0.18, 0.28, rnd);
        }
    }

    /// 걷는 사람을 벽과 기둥 밖으로. 발의 높이가 `p[1]`이다.
    pub(crate) fn push_ped(&self, p: &mut [f64; 3], v: &mut [f64; 3]) {
        const R: f64 = 0.42;
        let (y0, y1) = (p[1] + 0.35, p[1] + 1.5);
        let mut out = |p: &mut [f64; 3], q: [f64; 2], r: f64| {
            let (dx, dz) = (p[0] - q[0], p[2] - q[1]);
            let d = hypot(dx, dz);
            if d >= r || d < 1e-6 {
                return;
            }
            let (nx, nz) = (dx / d, dz / d);
            p[0] += nx * (r - d);
            p[2] += nz * (r - d);
            let into = v[0] * nx + v[2] * nz;
            if into < 0.0 {
                v[0] -= nx * into;
                v[2] -= nz * into;
            }
        };
        let (x, z) = (p[0], p[2]);
        for w in self.walls_at(x, z) {
            if w.y0 < y1 && w.y1 > y0 {
                let (_, q) = to_segment([p[0], p[2]], w.a, w.b);
                out(p, q, R);
            }
        }
        for q in self.posts_at(x, z) {
            if q.y0 < y1 && q.y1 > y0 {
                out(p, q.p, q.r + R);
            }
        }
    }
}
