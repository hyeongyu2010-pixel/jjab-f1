//! 비행(간단한 자세 직접 조종 모델)과 자율주행 보정.

use super::m;
use super::{cross, Car, Loc, TrackQuery, G};
use crate::vehicles::FSD;

/// 비행 조작 (`car.fI`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FlightInput {
    pub s: f64,
    pub up: f64,
    pub dn: f64,
    pub k: f64,
    pub hx: f64,
    pub hz: f64,
    pub hs: Option<f64>,
    /// 월드가 쓰는 값.
    pub want: Option<f64>,
}

impl Car {
    /// 비행을 시작한다. 비행할 수 있는 차(`d.fly`)만 부른다.
    pub fn takeoff(&mut self) {
        let Some(fly) = self.d.fly else { return };
        let r = self.r;
        self.air = 1;
        self.fly = fly.t;
        self.f_y = m::atan2(-r[2], -r[8]);
        self.f_p = m::asin(m::clamp(-r[5], -1.0, 1.0));
        self.f_b = 0.0;
        self.f_h = 26.0;
        self.f_g = self.loc.h;
        self.f_v = m::max(0.0, self.v[1]);
        self.f_i = FlightInput::default();
        self.v[1] = m::max(self.v[1], 9.0);
        if self.gear < 1 {
            self.gear = 1;
        }
        self.nitro = 0.0;
        self.dz = 0.0;
    }

    pub fn touchdown(&mut self) {
        let s = m::max(0.0, self.v_f);
        self.air = 0;
        self.fly = 0.0;
        self.fly_cd = self.d.fly.map_or(f64::NAN, |f| f.cd);
        self.w = [0.0; 3];
        let (rw, sag_f, sag_r, i) = (self.d.rw, self.sag_f, self.sag_r, self.loc.i);
        for w in &mut self.wh {
            w.om = s / rw;
            w.sx = 0.0;
            w.sy = 0.0;
            w.o.i = i;
            w.x = if w.front { sag_f } else { sag_r };
        }
        self.landed = true;
    }

    /// `air != 0`일 때의 `step`.
    pub fn fly_step<T: TrackQuery + ?Sized>(&mut self, track: &T, dt: f64) {
        let inp = self.f_i;
        let kk = 1.0 - m::exp(-dt * 5.0);
        let rest = self.hcg();
        let vt = self.d.push.map_or(f64::NAN, |p| p.vt);
        track.locate(self.p[0], self.p[2], self.p[1], self.loc.i, &mut self.loc);
        track.surface(&mut self.loc);
        let l: Loc = self.loc;
        let g_t = l.h;
        let g = self.fly_gh.unwrap_or(g_t);
        self.f_g += (g - self.f_g) * m::min(1.0, dt * 2.2);
        let mut a = self.f_y;
        let mut fx = m::sin(a);
        let mut fz = m::cos(a);
        let mut s = self.v[0] * fx + self.v[2] * fz;
        let mut sl = self.v[0] * -fz + self.v[2] * fx;
        let da;
        let bank;
        let pit;
        let mut nk = 0.0;
        let s0 = s;
        if self.air == 1 {
            let st = inp.s + m::or(inp.hs.map_or(f64::NAN, |hs| hs - inp.s), 0.0) * inp.k;
            s += ((self.thr * 75.0 * m::clamp((vt - s) / 8.0, 0.0, 1.0)
                - self.brk * 110.0 * m::clamp(s / 8.0, 0.0, 1.0))
                * (1.0 - inp.k)
                - (if self.thr < 0.05 && self.brk < 0.05 {
                    3.0 + s * 0.03
                } else {
                    0.0
                }) * m::clamp(s / 3.0, 0.0, 1.0)
                - inp.k * m::clamp((s - 90.0) * 2.0, 0.0, 170.0))
                * dt;
            sl *= m::exp(-dt * 3.0);
            da = -st * m::clamp(110.0 / m::max(s, 20.0), 0.3, 1.5) * (1.0 + inp.k);
            self.f_h = m::clamp(self.f_h + (inp.up - inp.dn) * 48.0 * dt, 5.0, 260.0);
            let vy = m::clamp((self.f_g + self.f_h - self.p[1]) * 1.9, -46.0, 46.0);
            self.v[1] += m::clamp(vy - self.v[1], -80.0 * dt, 80.0 * dt);
            if self.p[1] < g + 2.2 {
                self.v[1] = m::max(self.v[1], 8.0);
            }
            bank = st * 0.95;
            pit = m::atan2(self.v[1], m::max(m::abs(s), 26.0)) * 0.85;
            a += da * dt;
            fx = m::sin(a);
            fz = m::cos(a);
            self.v[0] = fx * s - fz * sl;
            self.v[2] = fz * s + fx * sl;
        } else {
            let i = l.i;
            let w = m::min(track.wl(i), track.wr(i)) - 2.6;
            let target = m::clamp(track.line(i), -w, w);
            let e = target - l.d;
            let ae = m::abs(e);
            let cap = match &self.f_prof {
                Some(prof) => f64::from(prof[i]) * 0.72,
                None => 40.0,
            };
            let tv = m::clamp(cap, 12.0, 56.0)
                * if ae > 30.0 {
                    m::max(0.25, 30.0 / ae)
                } else {
                    1.0
                };
            let lv =
                m::clamp(e * 2.0, -1.0, 1.0) * m::min(m::min(ae * 2.0, 46.0 + ae * 0.6), 320.0);
            let tx = l.ax * tv + l.az * lv;
            let tz = l.az * tv - l.ax * lv;
            let mut dx = tx - self.v[0];
            let mut dz = tz - self.v[2];
            let mm = m::hypot2(dx, dz);
            let q = 260.0 * dt;
            if mm > q {
                dx *= q / mm;
                dz *= q / mm;
            }
            self.v[0] += dx;
            self.v[2] += dz;
            let sp = m::hypot2(self.v[0], self.v[2]);
            let trk = m::atan2(l.ax, l.az);
            let want = if ae > 9.0 && sp > 9.0 {
                m::atan2(self.v[0], self.v[2])
            } else {
                trk
            };
            // 원본은 2π 대신 6.28318을 쓴다
            #[allow(clippy::approx_constant)]
            let y = ((want - a + std::f64::consts::PI) % 6.28318 + 6.28318) % 6.28318
                - std::f64::consts::PI;
            da = m::clamp(y * 4.5, -3.4, 3.4);
            a += da * dt;
            fx = m::sin(a);
            fz = m::cos(a);
            s = self.v[0] * fx + self.v[2] * fz;
            bank = m::clamp(-da * 0.5, -0.7, 0.7);
            let h = self.p[1] - g_t - rest;
            let ready = ae < 4.2 && mm < 20.0 && m::abs(y) < 0.3;
            let low_g = m::max(g, g_t);
            let mut vy = if ready || h < 3.0 && ae < 5.0 {
                -m::clamp(h * 2.3, 1.2, 40.0)
            } else {
                m::clamp((low_g + 7.0 + ae * 0.12 - self.p[1]) * 2.2, -60.0, 40.0)
            };
            if ready {
                vy += l.sl * tv;
            }
            self.v[1] += m::clamp(vy - self.v[1], -200.0 * dt, 200.0 * dt);
            nk = if ready {
                m::clamp(1.0 - h / 5.0, 0.0, 1.0)
            } else {
                0.0
            };
            pit = m::atan2(self.v[1], m::max(sp, 26.0)) * 0.6 * (1.0 - nk);
            if ready && h < 0.03 {
                self.land_s = Some(sp);
            }
            if self.p[1] < g_t + rest {
                self.p[1] = g_t + rest;
            }
        }
        self.f_y = a;
        self.f_p += (m::clamp(pit, -0.7, 0.7) - self.f_p) * kk;
        self.f_b += (bank - self.f_b) * (1.0 - m::exp(-dt * 4.0));
        self.p[0] += self.v[0] * dt;
        self.p[1] += self.v[1] * dt;
        self.p[2] += self.v[2] * dt;
        let cp = m::cos(self.f_p);
        let sp = m::sin(self.f_p);
        let cb = m::cos(self.f_b);
        let sb = m::sin(self.f_b);
        let mut f = [fx * cp, sp, fz * cp];
        let r0 = [-fz, 0.0, fx];
        let u0 = cross(r0, f);
        let mut u = [0, 1, 2].map(|k| u0[k] * cb + r0[k] * sb);
        if nk > 0.0 {
            u = [
                u[0] + (l.nx - u[0]) * nk,
                u[1] + (l.ny - u[1]) * nk,
                u[2] + (l.nz - u[2]) * nk,
            ];
            let len = m::hypot3(u[0], u[1], u[2]);
            u = u.map(|x| x / len);
            let d = f[0] * u[0] + f[1] * u[1] + f[2] * u[2];
            f = [0, 1, 2].map(|k| f[k] - u[k] * d);
            let mm = m::hypot3(f[0], f[1], f[2]);
            f = f.map(|x| x / mm);
        }
        self.from_axes(cross(f, u), u, f.map(|x| -x));
        self.rotm();
        self.w = [0.0, da, 0.0];
        let v = self.v;
        self.v_f = v[0] * f[0] + v[1] * f[1] + v[2] * f[2];
        self.v_r = 0.0;
        self.speed = m::hypot3(v[0], v[1], v[2]);
        let q = m::min(1.0, dt * 8.0);
        self.g_lon += ((s - s0) / dt / G - self.g_lon) * q;
        self.g_lat += (-da * s / G - self.g_lat) * q;
        self.g_vert = 1.0;
        self.df = 0.0;
        self.scrape = 0.0;
        self.tc = 1.0;
        self.p_mgu = 0.0;
        self.rpm += (9000.0 + self.thr * 10500.0 - self.rpm) * m::min(1.0, dt * 3.0);
        self.on_track = Some(if self.loc.e <= 0.0 { 4 } else { 0 });
        let r = self.r;
        let (sag_f, sag_r, p, h) = (self.sag_f, self.sag_r, self.p, self.loc.h);
        for w in &mut self.wh {
            w.fz = 0.0;
            w.kap = 0.0;
            w.slip = 0.0;
            w.fx = 0.0;
            w.fy = 0.0;
            w.x += ((if w.front { sag_f } else { sag_r }) - 0.06 - w.x) * q;
            w.om *= 1.0 - dt * 0.4;
            w.rot += w.om * dt;
            w.vx = 0.0;
            w.vy = 0.0;
            w.cx = p[0] + r[0] * w.lx + r[2] * w.lz;
            w.cy = h;
            w.cz = p[2] + r[6] * w.lx + r[8] * w.lz;
        }
        if self.land_s.is_some() {
            self.land_s = None;
            self.touchdown();
        }
    }

    /// 자율주행 정밀 보정: 계획한 라인에서 벗어난 만큼 옆으로 살짝 당긴다
    /// (`e`: 오차, `u`: 목표 옆 속도).
    pub fn hug(&mut self, e: f64, u: f64, dt: f64) {
        let Some(f) = FSD.get(self.fsd).and_then(|f| f.boost) else {
            return;
        };
        if self.on_track.is_none() || self.r[4] < 0.7 {
            return;
        }
        let l = self.loc;
        let w = self.v[0] * l.az - self.v[2] * l.ax;
        let a = m::clamp(-e * 75.0 + (u - w) * 19.0, -f.as_, f.as_)
            * m::clamp(self.speed / 20.0, 0.0, 1.0)
            * dt;
        self.v[0] += l.az * a;
        self.v[2] -= l.ax * a;
    }

    /// 자율주행 자세 보조: 차가 가는 쪽으로 코를 맞춘다
    /// (`r`: 원하는 회전 속도, 오른쪽 +).
    pub fn aim(&mut self, r: f64, dt: f64) {
        let Some(f) = FSD.get(self.fsd).and_then(|f| f.boost) else {
            return;
        };
        if self.r[4] < 0.7 {
            return;
        }
        self.w[1] -= m::clamp((r + self.w[1]) * 14.0, -f.as_ * 0.16, f.as_ * 0.16)
            * m::smooth(15.0, 50.0, self.speed)
            * dt;
    }
}
