//! `Car.step`: 1000 Hz로 부르는 경로. 할당하지 않는다.

use super::m;
use super::{
    brk_k, drift_k, lat_k, mf, mfn, mgu_limit, mu_load, pow_curve, tan_peak, Car, DriverKind, Loc,
    TrackQuery, G, KP, LX, MUX, MUY, RHO, SURF_DRAG, SURF_DRAG_OFF, SURF_MU, SURF_MU_OFF,
};
use crate::vehicles::{Grip, Shape, VehicleId};

/// 한 스텝 동안 모으는 힘(월드)과 토크(차체).
struct Acc {
    fx: f64,
    fy: f64,
    fz: f64,
    tx: f64,
    ty: f64,
    tz: f64,
    right: [f64; 3],
    up: [f64; 3],
    fwd: [f64; 3],
}

impl Acc {
    /// 월드 힘 `a`를 차체점 `l`에 준다.
    #[inline]
    fn add_at(&mut self, lx: f64, ly: f64, lz: f64, ax: f64, ay: f64, az: f64) {
        self.fx += ax;
        self.fy += ay;
        self.fz += az;
        let [rx, ry, rz] = self.right;
        let [ux, uy, uz] = self.up;
        let [fx, fy, fz] = self.fwd;
        let bx = ax * rx + ay * ry + az * rz;
        let by = ax * ux + ay * uy + az * uz;
        let bz = -(ax * fx + ay * fy + az * fz);
        self.tx += ly * bz - lz * by;
        self.ty += lz * bx - lx * bz;
        self.tz += lx * by - ly * bx;
    }
}

impl Car {
    /// `step(dt)`. `gp`는 접지력 단계.
    pub fn step<T: TrackQuery + ?Sized>(&mut self, track: &T, gp: &Grip, dt: f64) {
        if self.air != 0 {
            self.fly_step(track, dt);
            return;
        }
        let d0 = self.d;
        let s = self.spec;
        let cheat = m::truthy(s.cheat);
        let dz = self.dz;
        let dk = drift_k(self.kind);
        let fl_cap = if dz > 0.01 {
            self.m * G * (1.0 + (dk - 1.0) * if gp.lat > 1.05 { 1.0 } else { 0.2 }) / (dz * dz)
        } else {
            0.0
        };
        let gl = lat_k(&s, gp);
        let gb = brk_k(&s, gp);
        let ra = m::min(
            m::or(s.roll.unwrap_or(f64::NAN), 1.0),
            1.0 / (gl * gl * m::sqrt(gl)),
        );
        let (a_f, b_r, rw) = (d0.a, d0.b, d0.rw);
        let hcg = self.hcg();
        let gr = self.gears;
        let is_f1 = self.kind == VehicleId::F1;
        let rs = 12600.0 / d0.red;
        self.rotm();
        let r = self.r;
        let p = self.p;
        let v = self.v;
        let (ux, uy, uz) = (r[1], r[4], r[7]);
        let (rx, ry, rz) = (r[0], r[3], r[6]);
        let (fx, fy, fz) = (-r[2], -r[5], -r[8]);
        let v_f = v[0] * fx + v[1] * fy + v[2] * fz;
        let v_r = v[0] * rx + v[1] * ry + v[2] * rz;
        let spd = m::sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
        let kmh = v_f * 3.6;
        self.v_f = v_f;
        self.v_r = v_r;
        self.speed = spd;
        let mut acc = Acc {
            fx: 0.0,
            fy: -self.m * G,
            fz: 0.0,
            tx: 0.0,
            ty: 0.0,
            tz: 0.0,
            right: [rx, ry, rz],
            up: [ux, uy, uz],
            fwd: [fx, fy, fz],
        };
        // 드리프트 부스터: 타이어를 거치지 않고 차체를 앞으로 민다
        if self.nitro > 0.0 {
            let level = match self.nitro_l {
                0 => 1,
                l => l,
            };
            let base = [0.0, 0.8, 1.05, 1.3]
                .get(level)
                .copied()
                .unwrap_or(f64::NAN);
            let f = self.m
                * G
                * base
                * m::sqrt(dk)
                * (if self.on_track.unwrap_or(0) != 0 {
                    1.0
                } else {
                    0.4
                })
                * m::min(1.0, self.nitro / 0.3)
                * m::clamp((m::or(self.vtop, 345.0) * 1.12 / 3.6 - spd) / 8.0, 0.0, 1.0);
            acc.fx += fx * f;
            acc.fy += fy * f;
            acc.fz += fz * f;
            self.nitro = m::max(0.0, self.nitro - dt);
        }

        // --- 공력 ---
        track.locate(p[0], p[2], p[1], self.loc.i, &mut self.loc);
        track.surface(&mut self.loc);
        self.aero += m::clamp(
            self.aero_cmd * s.active_aero - self.aero,
            -dt * 7.0,
            dt * 4.0,
        );
        let h0 = (p[1] - self.loc.h) * uy - hcg + self.hr;
        let gh = if !is_f1 {
            1.0
        } else {
            1.0 + 0.9 * m::clamp(0.035 - h0, -0.05, 0.02) / 0.05 * 0.22
        };
        let qd = 0.5 * RHO * v_f * m::abs(v_f);
        let yaw = m::clamp(1.0 - 1.6 * m::abs(v_r) / m::max(12.0, spd), 0.35, 1.0);
        let dm = self.dm;
        let cl = s.cla * (self.wake_l) * yaw * (1.0 - 0.5 * self.aero) * gh;
        let cd = s.cda
            * self.wake_d
            * (1.0 - 0.37 * self.aero)
            * (1.0 + 0.16 * (dm.f + dm.r) + 0.06 * (dm.l + dm.k));
        self.df = if qd > 0.0 { qd * cl } else { 0.0 };
        if let Some(df_max) = s.df_max.filter(|&x| m::truthy(x)) {
            self.df = m::min(self.df, self.m * G * df_max);
        }
        if cheat {
            self.df = m::min(self.df, self.m * G * 14.0);
        }
        let d_f = self.df * s.aero_bal * (1.0 - 0.62 * dm.f);
        let d_r = self.df * (1.0 - s.aero_bal) * (1.0 - 0.58 * dm.r);
        let drag = qd * cd;
        self.df = d_f + d_r;
        acc.add_at(0.0, -0.05, -a_f, -ux * d_f, -uy * d_f, -uz * d_f);
        acc.add_at(0.0, 0.0, b_r, -ux * d_r, -uy * d_r, -uz * d_r);
        acc.add_at(0.0, 0.12, 0.0, -fx * drag, -fy * drag, -fz * drag);
        let ys = 0.5 * RHO * spd * v_r * 1.6;
        acc.add_at(0.0, 0.1, 0.75, -rx * ys, -ry * ys, -rz * ys);
        // 바람: 눈보라에서 살짝 밀린다
        if self.wind != [0.0; 2] {
            let [wx, wz] = self.wind;
            let k = 0.5 * RHO * m::hypot2(wx, wz) * 2.6;
            acc.add_at(0.0, 0.1, 0.25, wx * k, 0.0, wz * k);
        }
        // 자율주행: 언덕에서 뜨면 눌러 붙인다
        if self.fsd != 0 && self.push.is_some() && spd > 25.0 {
            let g = self.wh.iter().filter(|w| w.fz > 50.0).count() as f64;
            if g < 3.0 {
                acc.fy -= self.m * G * m::min(14.0, 3.0 + spd * 0.06) * (3.0 - g) / 3.0;
            }
        }
        // 전기 추진기: 타이어를 거치지 않고 차체를 민다
        if let Some(push) = self.push {
            if !self.hold && self.gear > 0 {
                let m0 = s.mass;
                let k = if push.fix {
                    1.0
                } else {
                    s.ice / d0.spec.ice.unwrap_or(f64::NAN)
                };
                let th = self.thr;
                let bk = self.brk;
                let soft = if self.tame { 0.4 } else { 1.0 };
                if th > 0.02 && bk < 0.1 && v_f < push.vt && uy > 0.5 {
                    let ratio = v_f / push.vt;
                    let mut a = push.a
                        * soft
                        * k
                        * th
                        * (1.0 - 0.35 * (ratio * ratio))
                        * (1.0 - dz)
                        * (if self.on_track.unwrap_or(0) != 0 {
                            1.0
                        } else {
                            0.5
                        })
                        * m::clamp((push.vt - v_f) / 6.0, 0.0, 1.0);
                    if v_f < push.v0 && dz < 0.1 && !self.tame && v_f > -1.0 {
                        a = m::min(3000.0 * th * th * k, (push.v0 + 0.3 - v_f) / dt);
                    }
                    let f = a * m0 + drag * m::clamp((push.vt - v_f) / 3.0, 0.0, 1.0);
                    acc.fx += fx * f;
                    acc.fy += fy * f;
                    acc.fz += fz * f;
                    let mass = self.m;
                    for w in &mut self.wh {
                        if w.fz > 50.0 {
                            w.om += f / mass * dt / rw;
                        }
                    }
                }
                if bk > 0.05 && v_f > 4.0 {
                    let f = push.b * m0 * bk * m::clamp((v_f - 4.0) / 12.0, 0.0, 1.0) / spd;
                    acc.fx -= v[0] * f;
                    acc.fy -= v[1] * f;
                    acc.fz -= v[2] * f;
                }
            }
        }

        // --- 구동계 ---
        let (om2, om3) = (self.wh[2].om, self.wh[3].om);
        let om_r = (om2 + om3) * 0.5;
        let g = self.gear;
        let ai = self.driver == DriverKind::Ai;
        let v_rev = if ai {
            14.0
        } else {
            m::clamp(
                m::or(d0.vlim.unwrap_or(f64::NAN), 345.0) * 0.42,
                95.0,
                200.0,
            ) / 3.6
        };
        let kpr = if g < 0 {
            v_rev * 3600.0 / d0.up
        } else {
            gr[g.max(1) as usize] * s.final_drive
        };
        let rpm_w = om_r * rw * 3.6 / kpr * 1000.0;
        let mut thr = self.thr;
        if self.hold {
            thr = 0.0;
        }
        if self.shift_t > 0.0 {
            self.shift_t -= dt;
            thr *= if self.shift_up == Some(true) {
                0.05
            } else {
                0.15
            };
        }
        // 클러치
        let slip_rpm = if d0.shape == Shape::Ev {
            m::abs(rpm_w)
        } else if g == 1 || g == -1 {
            let engine = if self.hold {
                4500.0 + 6500.0 * self.thr
            } else {
                (if v_f < 1.0 && thr < 0.02 {
                    3400.0
                } else {
                    5200.0
                }) + 4600.0 * thr
            };
            m::max(m::abs(rpm_w), engine / rs)
        } else {
            m::max(m::abs(rpm_w), 3500.0 / rs)
        };
        let clutch_rate = if g == 1 && m::abs(rpm_w) < 9000.0 / rs {
            14.0
        } else {
            90.0
        };
        self.rpm += (m::min(slip_rpm, 13100.0 / rs) - self.rpm) * m::min(1.0, dt * clutch_rate);
        let w_a = m::max(m::abs(om_r), 7.0);
        let p_i = s.ice
            * 1000.0
            * pow_curve(self.rpm * rs, d0.shape)
            * thr
            * m::or(s.eff.unwrap_or(f64::NAN), 0.96)
            * (1.0 - 0.45 * dm.e)
            * match d0.vlim.filter(|&x| m::truthy(x)) {
                Some(vlim) => m::clamp((vlim - kmh) * 0.5 + 1.0, 0.0, 1.0),
                None => 1.0,
            };
        // MGU-K 전개/회생
        let lim = if cheat {
            1.0
        } else {
            mgu_limit(kmh, self.boost)
        };
        let pm = s.mgu * 1000.0;
        let mut pk = 0.0;
        let frac = self.soc / s.battery;
        if thr > 0.3 && self.soc > 0.02 && !self.hold {
            let need = match self.deploy_mode {
                0 => 0.5,
                2 => 0.04,
                _ => 0.22,
            };
            let keep = need * m::clamp((kmh - 120.0) / 170.0, 0.0, 1.0);
            pk = if self.boost {
                pm * lim
            } else {
                pm * lim * m::clamp((frac - keep) / 0.12, 0.0, 1.0)
            };
            pk *= m::clamp((thr - 0.3) / 0.6, 0.0, 1.0);
            if cheat {
                pk = pm;
            }
        }
        let w2 = self.wh[2];
        let w3 = self.wh[3];
        if self.tc_on && dz < 0.3 {
            let ks = if d0.awd {
                m::max_of([w2.kap, w3.kap, m::min(self.wh[0].kap, self.wh[1].kap)])
            } else {
                m::max(w2.kap, w3.kap)
            };
            let ks = m::or(ks, 0.0);
            let sy2 = m::max(m::abs(w2.sy), m::abs(w3.sy));
            let lim2 = KP * 0.95 * m::sqrt(m::max(0.1, 1.0 - sy2 * sy2));
            let target = if ks > lim2 {
                1.0 - (ks - lim2) * 14.0
            } else {
                1.04
            };
            self.tc += m::clamp(target - self.tc, -dt * 40.0, dt * 7.0);
            self.tc = m::clamp(self.tc, 0.04, 1.0);
        } else {
            self.tc = 1.0;
        }
        let mut pw = (p_i + pk) * self.tc;
        if self.shift_t > 0.0 {
            pw = m::min(pw, pk * self.tc);
        }
        let mut e_t = m::min(
            pw / w_a,
            if is_f1 {
                (if cheat { 60.0 } else { 1.0 }) * 8200.0 * m::max(1.0, (s.ice + s.mgu) / 750.0)
            } else {
                self.m * 14.0 * m::or(s.tq.unwrap_or(f64::NAN), 1.0) * rw
            },
        );
        if cheat {
            e_t *= m::clamp((self.wh[0].fz + self.wh[1].fz) / (self.m * 1.6), 0.02, 1.0);
        }
        // 후진: 네 바퀴가 땅을 미는 힘을 차체에 바로 준다
        if g == -1 {
            e_t = 0.0;
            let on = self.wh.iter().filter(|w| w.fz > 50.0).count();
            if on > 1 && uy > 0.4 {
                if thr > 0.02 {
                    let base = if ai {
                        4.4
                    } else if self.push.is_some() {
                        14.0
                    } else if d0.spec.mass.is_some_and(|x| x > 6000.0) {
                        4.5
                    } else {
                        9.5
                    };
                    let a = thr
                        * base
                        * (if self.on_track.unwrap_or(0) != 0 {
                            1.0
                        } else {
                            0.55
                        })
                        * m::clamp((v_rev + v_f) / 5.0, 0.0, 1.0)
                        * (1.0 - 0.45 * m::clamp(-v_f / v_rev, 0.0, 1.0))
                        * (1.0 - 0.4 * dm.e)
                        * (on as f64 / 4.0)
                        + drag / self.m * m::clamp(-v_f / 5.0, 0.0, 1.0);
                    let f = self.m * a;
                    acc.fx -= fx * f;
                    acc.fy -= fy * f;
                    acc.fz -= fz * f;
                    for w in &mut self.wh {
                        if w.fz > 50.0 {
                            w.om -= a * dt / rw;
                        }
                    }
                }
                // 빠르게 후진해도 돌지 않게 회전을 잡아 준다
                if v_f < -5.0 && !ai {
                    let rt = v_f * m::tan(self.steer * s.lock * 0.01745) / (a_f + b_r);
                    let k = m::smooth(5.0, 16.0, -v_f);
                    self.w[1] -= m::clamp((rt + self.w[1]) * 9.0, -14.0, 14.0) * k * dt;
                    let f = m::clamp(-v_r * 5.0, -9.0, 9.0) * k * self.m;
                    acc.fx += rx * f;
                    acc.fz += rz * f;
                }
            }
        }
        if pk > 0.0 {
            self.soc = m::max(
                0.0,
                self.soc
                    - if cheat {
                        0.0
                    } else {
                        pk * self.tc * dt / 0.95e6
                    },
            );
        }
        // 엔진 브레이크
        let eb = if thr < 0.05 && m::abs(v_f) > 3.0 {
            210.0 * (self.rpm / 10000.0) * 28.0 / kpr * 0.33
        } else {
            0.0
        };

        // --- 브레이크 (회생 협조) ---
        let mut b_f = 0.0;
        let mut b_rr = 0.0;
        let mut reg = 0.0;
        let brk = if self.hold { 1.0 } else { self.brk };
        if brk > 0.0 {
            let pd = self.brake_max
                * gb
                * brk
                * m::clamp(
                    0.62 + self.df / (self.m * G) * 0.44,
                    0.62,
                    if cheat { 6.0 } else { 1.3 },
                );
            b_f = pd * s.bias;
            b_rr = pd * (1.0 - s.bias);
            if self.abs_on {
                for a in 0..2 {
                    let (l_w, r_w) = (self.wh[a * 2], self.wh[a * 2 + 1]);
                    let k = m::or(m::min(l_w.kap, r_w.kap), 0.0);
                    let sa = m::max(m::abs(l_w.sy), m::abs(r_w.sy));
                    let l = -KP
                        * (if a != 0 { 0.85 } else { 1.0 })
                        * m::sqrt(m::max(0.06, 1.0 - sa * sa));
                    let target = if k < l { 1.0 + (k - l) * 16.0 } else { 1.05 };
                    self.abs[a] += m::clamp(target - self.abs[a], -dt * 50.0, dt * 16.0);
                    self.abs[a] = m::clamp(self.abs[a], 0.06, 1.0);
                }
            } else {
                self.abs = [1.0, 1.0];
            }
            b_f *= self.abs[0];
            b_rr *= self.abs[1];
            // 뒷바퀴 제동 배분
            if m::truthy(gp.esc) && self.abs_on {
                let sr = m::max(m::abs(w2.sy), m::abs(w3.sy));
                let ld =
                    (w2.fz + w3.fz) / m::max(1.0, w2.fz + w3.fz + self.wh[0].fz + self.wh[1].fz);
                let q = b_rr
                    * m::clamp(ld / (1.0 - s.bias) * 0.95, 0.25, 1.0)
                    * m::clamp(1.15 - sr * 0.8, 0.2, 1.0);
                b_f += (b_rr - q) * self.abs[0];
                b_rr = q;
            }
            reg = m::min(
                m::min(s.harvest * 1000.0, b_rr * m::abs(om_r)),
                500.0 * 6.0 * 60.0 * w_a,
            );
            if v_f < 14.0 {
                reg = 0.0;
            }
        } else if thr < 0.05 && v_f > 25.0 {
            reg = m::min(130e3, s.harvest * 370.0);
            b_rr += reg / w_a;
        }
        if reg > 0.0 {
            let e = m::min(
                m::min(reg * dt * 0.9e-6, s.battery - self.soc),
                8.5 * s.battery / 4.0 - self.lap_harv,
            );
            if e > 0.0 {
                self.soc += e;
                self.lap_harv += e;
            }
        }
        self.p_mgu = if pk > 0.0 { pk * self.tc } else { -reg };

        // --- 바퀴 ---
        let st = self.steer * s.lock * std::f64::consts::PI / 180.0 * (1.0 - 0.22 * dm.f)
            + (dm.l - dm.k) * 0.016;
        let mut on_track = 0u32;
        let ir_k = 377.0 / kpr / 2.63;
        let ir = 1.35 + 0.5 * 0.016 * (ir_k * ir_k);
        let lock_lim = 180.0 + s.diff * (m::abs(e_t) * 0.5 + eb + 120.0);
        // 원본의 `W2`, `W3`는 참조라서 위의 제동 추진이 바꾼 회전 속도가 보인다
        let om_diff = self.wh[2].om - self.wh[3].om;
        let lock_t = m::clamp(om_diff * 0.22 * ir / dt, -lock_lim, lock_lim);
        let [w0, w1, wz] = self.w;
        let of = m::or(s.off.unwrap_or(f64::NAN), 0.0);
        let trav = d0.trav.filter(|&x| m::truthy(x));
        let tv_lim = trav.unwrap_or(0.075);
        let bs = if trav.is_some() {
            m::max(2.6e5, self.kf * 5.0)
        } else {
            9e5
        };
        let compound = self.tyre.compound();
        let tm = self.tyre_model;
        let mfn = mfn();
        let pushed = self.push.is_some();
        let mean_fz = tm.sim.map_or(0.0, |_| {
            (self.wh.iter().map(|w| w.fz).sum::<f64>() / 4.0).max(500.0)
        });
        let mut ground = 0u32;
        for i in 0..4 {
            let mut w = self.wh[i];
            let fr = i < 2;
            let lx = w.lx;
            let lz = w.lz;
            let ly = rw - hcg; // 허브 높이 기준점
            let px = p[0] + rx * lx + ux * ly - fx * lz;
            let py = p[1] + ry * lx + uy * ly - fy * lz;
            let pz = p[2] + rz * lx + uz * ly - fz * lz;
            let hint = w.o.i;
            track.locate(px, pz, py, hint, &mut w.o);
            track.surface(&mut w.o);
            let o = w.o;
            w.surf = o.surf;
            let surf = usize::from(o.surf);
            let (nx, ny, nz) = (o.nx, o.ny, o.nz);
            let un = ux * nx + uy * ny + uz * nz;
            if un < 0.2 {
                w.fz = 0.0;
                w.om *= 0.999;
                self.wh[i] = w;
                continue;
            }
            let gap = (py - o.h) * ny / un;
            let sag = if fr { self.sag_f } else { self.sag_r };
            let k = if fr { self.kf } else { self.kr };
            let c = if fr { self.cf } else { self.cr };
            let x = (if self.lost[i] { rw * 0.42 } else { rw }) + sag - gap;
            w.xv = x;
            // 접지점 속도
            let cy = ly - gap;
            let bx = w1 * lz - wz * cy;
            let by = wz * lx - w0 * lz;
            let bz = w0 * cy - w1 * lx; // ω×r (차체)
            let vx = v[0] + rx * bx + ux * by - fx * bz;
            let vy = v[1] + ry * bx + uy * by - fy * bz;
            let vz = v[2] + rz * bx + uz * by - fz * bz;
            let vn = vx * nx + vy * ny + vz * nz;
            w.x = x;
            if x <= 0.0 {
                w.fz = 0.0;
                w.kap = 0.0;
                w.om += if fr { 0.0 } else { (e_t * 0.5) / ir * dt };
                w.om *= 1.0 - dt * if brk > 0.0 { 20.0 } else { 0.3 };
                w.rot += w.om * dt;
                self.wh[i] = w;
                continue;
            }
            let op = self.wh[i ^ 1].x;
            let mut n = k * x - c * vn
                + (if fr { self.arf } else { self.arr }) * (x - m::max(op, 0.0)) * 0.5;
            if x > sag + tv_lim {
                n += (x - sag - tv_lim) * bs;
            }
            if n < 0.0 {
                n = 0.0;
            }
            if n > 60000.0 && !cheat {
                n = 60000.0;
            }
            w.fz = n;
            ground += 1;
            // 바퀴 방향
            let a = if fr {
                st * (1.0 + (if lx > 0.0 { 1.0 } else { -1.0 }) * st * 0.12)
            } else {
                0.0
            };
            let ca = m::cos(a);
            let sa = m::sin(a);
            let mut hx = fx * ca + rx * sa;
            let mut hy = fy * ca + ry * sa;
            let mut hz = fz * ca + rz * sa;
            let hn = hx * nx + hy * ny + hz * nz;
            hx -= nx * hn;
            hy -= ny * hn;
            hz -= nz * hn;
            let hl = 1.0 / m::sqrt(hx * hx + hy * hy + hz * hz);
            hx *= hl;
            hy *= hl;
            hz *= hl;
            let sx = hy * nz - hz * ny;
            let sy = hz * nx - hx * nz;
            let sz = hx * ny - hy * nx; // 바퀴 우측
            let vlong = vx * hx + vy * hy + vz * hz;
            let vlat = vx * sx + vy * sy + vz * sz;
            let av = m::abs(vlong);
            let vref = m::max(av, 3.2);
            // 타이어 상태 → 마찰
            let (g_t, g_w, c_mu) = if let Some(sim) = &tm.sim {
                let scale = if cheat { 0.0 } else { sim.scale };
                (
                    crate::tyre::temp_grip(w.temp, self.tyre, scale),
                    crate::tyre::wear_grip(w.wear, scale),
                    crate::tyre::SIM_MU[self.tyre as usize],
                )
            } else {
                let dtm = (w.temp - compound.t)
                    / if w.temp < compound.t {
                        tm.window_cold
                    } else {
                        tm.window_hot
                    };
                let g_t = 1.0
                    - tm.temp_grip_loss
                        * m::min(tm.temp_loss_cap, dtm * dtm)
                        * (1.0 - tm.hold_factor * gp.hold);
                let g_w = 1.0 - tm.wear_quad * w.wear * w.wear - tm.wear_lin * w.wear;
                (g_t, g_w, compound.mu)
            };
            let off = if o.e < -1.0 { 0.0 } else { 0.02 };
            let loose = o.surf == 2 || o.surf == 3 || o.surf > 5;
            let loose_grip = if loose {
                (gp.off + m::or(s.off_g.unwrap_or(f64::NAN), 0.0)) * (1.0 - of)
            } else {
                0.0
            };
            let mut mu = s.grip
                * c_mu
                * g_t
                * g_w
                * (SURF_MU[surf] + (SURF_MU_OFF[surf] - SURF_MU[surf]) * of + loose_grip - off)
                * mu_load(n / if cheat { 6.0 } else { 1.0 })
                * if cheat {
                    m::max(1.0, 0.5 + SURF_MU[surf] * 0.5)
                } else {
                    1.0
                };
            mu *= 1.0
                - 0.2
                    * (if i % 2 == 1 { dm.k } else { dm.l })
                    * if fr {
                        0.6 + 0.4 * dm.f
                    } else {
                        0.6 + 0.4 * dm.r
                    };
            let slick = w.slick;
            if slick.loss != 0.0 {
                mu *= 1.0 - slick.loss;
            }
            // 미끄러운 노면: 최대 접지의 미끄럼이 넓고 그 뒤로 덜 떨어진다
            let wide = 1.0 + 0.8 * slick.soft;
            let hold = gp.hold + (1.0 - gp.hold) * 0.75 * slick.soft;
            if self.lost[i] {
                mu *= 0.28;
                self.scrape = m::min(1.0, self.scrape + dt * spd * 0.6);
            }
            w.mu = mu;
            let slip_angle = vlat / vref / (tan_peak() * wide);
            let tsy = m::clamp(slip_angle, -8.0, 8.0)
                * if dz > 0.01 && !fr {
                    1.0 - dz * m::max(0.0, 1.0 - 2.6 / m::max(2.6, m::abs(slip_angle)))
                } else {
                    1.0
                };
            w.sy += (tsy - w.sy) * (1.0 - m::exp(-m::max(av, 4.0) * dt / 0.28)); // 이완 길이
            let kap0 = (w.om * rw - vlong) / vref;
            let kr0 = kap0 / (KP * wide);
            let s0 = m::sqrt(kr0 * kr0 + w.sy * w.sy) + 1e-6;
            let mv = mf(s0) * mfn;
            let mh = if s0 > 1.0 { mv + (1.0 - mv) * hold } else { mv };
            let sec = n * mu * mh / s0;
            // 할선 강성
            let kb = if kap0 < 0.0 {
                1.0 + (gb - 1.0) * m::min(1.0, -kap0 / 0.02)
            } else {
                1.0
            };
            // 토크
            let mut drv = 0.0;
            let mut br = if fr { b_f * 0.5 } else { b_rr * 0.5 };
            if !fr {
                drv =
                    e_t * (if d0.awd { 0.3 } else { 0.5 }) + if i == 2 { -lock_t } else { lock_t };
                br += eb * 0.5;
            } else if d0.awd {
                drv = e_t * 0.2 * m::clamp(1.0 - (w.kap - KP * 1.3) * 5.0, 0.05, 1.0);
            }
            let inertia = if fr { 1.05 } else { ir };
            let cs = sec * MUX * kb * m::or(s.mx.unwrap_or(f64::NAN), 1.0) / (KP * wide) / vref;
            let sdg = SURF_DRAG[surf] + (SURF_DRAG_OFF[surf] - SURF_DRAG[surf]) * of;
            let rr = n * (0.011 + sdg) * rw;
            let mut om = (w.om + dt / inertia * (drv + rw * cs * vlong))
                / (1.0 + dt / inertia * rw * rw * cs);
            let bt = (br + rr * 0.3) * dt / inertia / (1.0 + dt / inertia * rw * rw * cs);
            om = if om > 0.0 {
                m::max(0.0, om - bt)
            } else {
                m::min(0.0, om + bt)
            };
            w.om = om;
            w.rot += om * dt;
            if w.rot > 1e4 {
                w.rot -= std::f64::consts::PI * 2.0 * 1500.0;
            }
            let kap = (om * rw - vlong) / vref;
            w.kap = kap;
            let mut f_long = cs * (om * rw - vlong);
            let mut f_lat = -sec * MUY * gl * w.sy;
            if av < 1.2 {
                f_lat -= vlat * n * 0.4 * (1.0 - dz);
            }
            if m::truthy(fl_cap) {
                let c = fl_cap * if fr { 0.42 } else { 0.24 };
                f_lat = m::clamp(f_lat, -c, c);
                f_long = m::min(f_long, fl_cap * if fr { 0.16 } else { 0.3 });
            }
            let f_max = n * mu * 2.04 * m::max(gl, kb);
            let f_len = m::hypot2(f_long, f_lat);
            if f_len > f_max {
                f_long *= f_max / f_len;
                f_lat *= f_max / f_len;
            }
            if o.surf > 1 && o.surf != 4 {
                let dg = n * sdg * m::clamp(vlong / 4.0, -1.0, 1.0) * if cheat { 0.2 } else { 1.0 };
                f_long -= dg;
            }
            f_long -= m::clamp(vlong, -1.0, 1.0) * n * 0.011;
            if slick.drag != 0.0 {
                f_long -= n * slick.drag * m::clamp(vlong / 4.0, -1.0, 1.0);
            }
            w.fx = f_long;
            w.fy = f_lat;
            w.slip = s0;
            w.vx = vlong;
            w.vy = vlat;
            if o.surf < 2 || o.e <= 0.0 {
                on_track += 1;
            }
            // 접지력을 올린 만큼 옆 힘의 작용점을 높여 전복 방지
            if ra < 1.0 {
                acc.add_at(
                    lx,
                    cy,
                    lz,
                    nx * n + hx * f_long,
                    ny * n + hy * f_long,
                    nz * n + hz * f_long,
                );
                acc.add_at(lx, cy * ra, lz, sx * f_lat, sy * f_lat, sz * f_lat);
            } else {
                acc.add_at(
                    lx,
                    cy,
                    lz,
                    nx * n + hx * f_long + sx * f_lat,
                    ny * n + hy * f_long + sy * f_lat,
                    nz * n + hz * f_long + sz * f_lat,
                );
            }
            w.cx = px - ux * gap;
            w.cy = o.h;
            w.cz = pz - uz * gap;
            // 온도/마모
            let vs = m::hypot2(om * rw - vlong, vlat);
            if let Some(sim) = &tm.sim {
                sim.step(
                    &mut w,
                    self.tyre,
                    m::hypot2(f_long, f_lat) / gl,
                    n / mean_fz,
                    vs,
                    av,
                    loose && of == 0.0,
                    // 로프에 끌려가는 차의 타이어는 닳지 않는다
                    !cheat && !self.god && self.rope.is_none(),
                    dt,
                );
            } else {
                let heat = m::min(vs, 30.0) * m::hypot2(f_long, f_lat) / (gl * gl);
                let ev = if pushed { tm.push_heat } else { 1.0 };
                w.temp += dt
                    * (heat * tm.heat_rate * (if fr { tm.heat_front } else { tm.heat_rear }) * ev
                        - (w.temp - tm.ambient) * (tm.cooling + av * tm.cooling_speed)
                        - (w.temp - w.core) * tm.core_exchange
                        + n * av * tm.load_heat * ev);
                w.core += dt * (w.temp - w.core) * tm.core_rate;
                if w.temp > tm.max_temp {
                    w.temp = tm.max_temp;
                }
                w.wear = m::min(
                    1.0,
                    w.wear
                        + heat * dt * tm.wear_rate * compound.wear * if cheat { 0.0 } else { 1.0 },
                );
            }
            self.wh[i] = w;
        }
        self.on_track = Some(on_track);
        if ground != 0 {
            if self.air_t > 0.35 {
                self.jumped = self.air_t;
            }
            self.air_t = 0.0;
        } else {
            self.air_t = m::or(self.air_t, 0.0) + dt;
        }
        // 점프 중 자세: 진행 방향에 맞춰 천천히 수평으로
        if ground == 0 && (m::truthy(of) || self.fsd != 0) && self.air_t > 0.05 && uy > 0.2 {
            let fall = m::clamp(v[1] / m::max(spd, 8.0), -0.3, 0.3) * 0.55;
            let pe = m::clamp(fy - fall, -0.6, 0.6);
            let re = m::clamp(ry, -0.6, 0.6);
            acc.tx += (-w0 * 2.4 - pe * 5.5) * self.iz;
            acc.tz += (-wz * 2.8 - re * 7.0) * self.ix;
            acc.ty -= w1 * 1.2 * self.iy;
        }

        // --- 바닥 접촉 ---
        self.scrape *= 1.0 - dt * 12.0;
        let mut o = Loc::default();
        for lz in d0.floor {
            for lx in LX {
                let ly = self.hr - hcg;
                let px = p[0] + rx * lx + ux * ly - fx * lz;
                let py = p[1] + ry * lx + uy * ly - fy * lz;
                let pz = p[2] + rz * lx + uz * ly - fz * lz;
                o.i = self.loc.i;
                track.locate(px, pz, py, o.i, &mut o);
                track.surface(&mut o);
                let pen = o.h - py;
                if pen > 0.0 {
                    let bx = w1 * lz - wz * ly;
                    let by = wz * lx - w0 * lz;
                    let bz = w0 * ly - w1 * lx;
                    let vx = v[0] + rx * bx + ux * by - fx * bz;
                    let vy = v[1] + ry * bx + uy * by - fy * bz;
                    let vz = v[2] + rz * bx + uz * by - fz * bz;
                    let vn = vx * o.nx + vy * o.ny + vz * o.nz;
                    let n = m::max(0.0, m::min(6e5 * pen, 30000.0) - 9000.0 * vn);
                    let tvx = vx - vn * o.nx;
                    let tvy = vy - vn * o.ny;
                    let tvz = vz - vn * o.nz;
                    let tv = m::hypot3(tvx, tvy, tvz) + 0.5;
                    let f = n * 0.16 / tv;
                    acc.add_at(
                        lx,
                        ly,
                        lz,
                        o.nx * n - tvx * f,
                        o.ny * n - tvy * f,
                        o.nz * n - tvz * f,
                    );
                    if tv > 20.0 {
                        self.scrape = m::min(1.0, self.scrape + dt * 30.0);
                    }
                }
            }
        }

        // --- 적분 ---
        let im = 1.0 / self.m;
        let ax = acc.fx * im;
        let ay = acc.fy * im;
        let az = acc.fz * im;
        self.v[0] += ax * dt;
        self.v[1] += ay * dt;
        self.v[2] += az * dt;
        self.p[0] += self.v[0] * dt;
        self.p[1] += self.v[1] * dt;
        self.p[2] += self.v[2] * dt;
        let f = m::min(1.0, dt * 14.0);
        self.g_lon += ((ax * fx + ay * fy + az * fz) / G - self.g_lon) * f;
        self.g_lat += ((ax * rx + ay * ry + az * rz) / G - self.g_lat) * f;
        self.g_vert += ((ax * ux + (ay + G) * uy + az * uz) / G - self.g_vert) * f;
        let i_x = self.iz; // x축=피치, y=요, z=롤
        let i_y = self.iy;
        let i_z = self.ix;
        self.w[0] += dt * (acc.tx - (i_z - i_y) * w1 * wz) / i_x;
        self.w[1] += dt * (acc.ty - (i_x - i_z) * wz * w0) / i_y;
        self.w[2] += dt * (acc.tz - (i_y - i_x) * w0 * w1) / i_z;
        // 드리프트: 목표 각도(dB)까지 차머리를 돌리고 그 각도를 유지
        if dz > 0.01 && !self.hold {
            let be = if spd > 4.0 {
                m::atan2(v_r, m::max(v_f, 0.5))
            } else {
                0.0
            };
            let k = m::clamp((spd - 4.0) / 5.0, 0.0, 1.0);
            let want = (-self.g_lat * G / m::max(spd, 8.0)
                + m::clamp((self.d_b - be) * 4.6, -2.6, 2.6))
                * k
                + self.d_b * 4.2 * self.thr * (1.0 - k);
            self.w[1] += dt * dz * 9.0 * (want - self.w[1]);
        }
        // 자세 제어: 뒤가 미끄러지기 시작하면 차머리를 진행 방향으로 되돌림
        let ek = if self.nitro > 0.0 {
            m::max(gp.esc, 1.2)
        } else {
            gp.esc
        };
        if m::truthy(ek)
            && (self.esc_on || self.nitro > 0.0)
            && !cheat
            && v_f > 5.0
            && !self.hold
            && dz < 0.5
        {
            let sr = m::max(m::abs(self.wh[2].sy), m::abs(self.wh[3].sy));
            let be = m::atan2(v_r, v_f);
            let act = m::clamp((m::max(sr, m::abs(be) * 9.0) - 0.8) / 0.7, 0.0, 1.0)
                * m::min(1.0, v_f / 12.0);
            if act > 0.0 {
                let ex = self.w[1] + self.g_lat * G / m::max(v_f, 8.0);
                self.w[1] +=
                    dt * act * (1.0 - 2.0 * dz) * ek * m::clamp(-ex * 7.0 - be * 16.0, -9.0, 9.0);
            }
        }
        let wm = 1.0 - dt * 0.15;
        self.w[0] *= wm;
        self.w[1] *= wm;
        self.w[2] *= wm;
        let [qx, qy, qz, qw] = self.q;
        let h = dt * 0.5;
        let w = self.w;
        let q = &mut self.q;
        q[0] += h * (qw * w[0] + qy * w[2] - qz * w[1]);
        q[1] += h * (qw * w[1] + qz * w[0] - qx * w[2]);
        q[2] += h * (qw * w[2] + qx * w[1] - qy * w[0]);
        q[3] -= h * (qx * w[0] + qy * w[1] + qz * w[2]);
        let ql = 1.0 / m::hypot4(q[0], q[1], q[2], q[3]);
        q[0] *= ql;
        q[1] *= ql;
        q[2] *= ql;
        q[3] *= ql;
        if self.hold || (brk > 0.2 && spd < 0.4 && thr < 0.05) {
            self.v[0] *= 0.9;
            self.v[2] *= 0.9;
            self.w[1] *= 0.9;
            for w in &mut self.wh {
                w.om *= 0.8;
            }
        }
    }
}
