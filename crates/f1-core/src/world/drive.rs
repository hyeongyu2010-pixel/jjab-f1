//! 플레이어 운전: 주행 보조, 후진, 드리프트 부스터, 비행.

use std::f64::consts::PI;

use super::*;
use crate::jsmath::{atan2, max, min, or, smooth};

impl World {
    /// 플레이어가 탄 차의 한 틱 (`pilotCar`).
    pub(crate) fn pilot_car(&mut self, i: usize, h: f64) {
        if self.cars[i].d.hook.is_some() {
            if let Some(link) = self.cars[i].hook_r {
                let inp = self.player().input;
                if let Some(r) = self.ropes.iter_mut().find(|r| r.rope.id == link.rope) {
                    if !r.rope.far {
                        r.rope.reel = if inp.boost {
                            1.0
                        } else if inp.dn {
                            -1.0
                        } else {
                            0.0
                        };
                    }
                }
            }
        }
        if self.cars[i].air != 0 {
            self.fly_in(i, h);
            return;
        }
        if self.entries[i].ap.is_some() {
            self.auto_drive(i, h);
            return;
        }
        self.cars[i].esc_on = self.options.assist.steer;
        self.drive(i, h);
        let c = &mut self.cars[i];
        if c.dead || c.wait_tow {
            c.thr = 0.0;
            if c.wait_tow {
                c.brk = max(c.brk, 0.6);
            }
        }
    }

    /// 조작을 차에 전한다 (`drive`).
    fn drive(&mut self, i: usize, h: f64) {
        let t = self.track.clone();
        let inp = self.player().input;
        let assist = self.options.assist;
        let (v, lock, push, f1) = {
            let c = &self.cars[i];
            (
                c.v_f,
                c.spec.lock * PI / 180.0,
                c.d.push.is_some(),
                c.kind == VehicleId::F1,
            )
        };
        let cmd = inp.steer;
        let us0 = self.player().us;
        let rate = if inp.analog {
            14.0
        } else if cmd.abs() < us0.abs() || cmd * us0 < 0.0 {
            5.4
        } else {
            2.9 + or(inp.sens, 0.0)
        } * if push && !inp.analog {
            1.0 - 0.22 * smooth(6.0, 20.0, v) - 0.33 * smooth(90.0, 260.0, v)
        } else {
            1.0
        };
        let us = us0 + clamp(cmd - us0, -rate * h, rate * h);
        self.pl().us = us;
        let c = &mut self.cars[i];
        c.tc_on = assist.tc;
        c.abs_on = assist.abs;
        c.auto = assist.gear;
        let mut thr = if c.gear < 0 { inp.brk } else { inp.thr };
        let mut brk = if c.gear < 0 { inp.thr } else { inp.brk };
        if v.abs() < 1.4 && inp.thr < 0.05 && inp.brk < 0.05 && !c.hold {
            brk = 0.4; // 멈추면 자동으로 정차 유지
        }
        self.drift_in(i, h, v);
        let c = &mut self.cars[i];
        let fast = max(
            if assist.steer {
                smooth(5.0, 15.0, v.abs())
            } else {
                0.0
            },
            or(c.dz, 0.0),
        );
        let b = c.d.a; // 원본은 앞 축 거리를 쓴다
        let tf = if v.abs() > 3.0 && v > 0.0 {
            atan2(c.v_r - c.w[1] * b, v)
        } else {
            0.0
        };
        let am = 0.1155 * if f1 { 1.06 } else { 1.12 };
        let mut d = us
            * lock
            * if assist.steer {
                1.0
            } else {
                1.0 / (1.0 + max(0.0, v - 12.0) * 0.035)
            };
        if fast > 0.0 {
            let k = if v < -4.0 {
                min(1.0, 7.5 * (c.d.a + c.d.b) / (v * v * am))
            } else if push {
                1.0 - 0.72 * smooth(4.0, 14.0, v) * (1.0 - us.abs())
            } else {
                1.0
            };
            d = d * (1.0 - fast) + clamp(tf + us * am * k, -lock, lock) * fast;
        }
        let st = clamp(d / lock, -1.0, 1.0);
        c.steer += clamp(st - c.steer, -h * 9.0, h * 9.0);
        if assist.steer && v > 12.0 && !(c.dz > 0.15) {
            let sl = max(c.wh[2].sy.abs(), c.wh[3].sy.abs());
            if sl > 1.05 {
                thr *= clamp(1.0 - (sl - 1.05) * 1.6, 0.15, 1.0);
            }
        }
        if assist.brake && c.gear > 0 && self.phase == Phase::Race {
            let j = t.idx(c.loc.i as i64 + round((v * 0.06 + 1.0) / t.ds) as i64);
            let mut limit = f64::from(self.players[self.sw].prof[j]);
            // 식거나 닳은 타이어는 더 일찍 더 많이 줄인다
            let grip = c.tyre_grip() * c.road_grip;
            if grip < 0.995 {
                let prof = &self.players[self.sw].prof;
                let k = grip.powf(0.55);
                let decel = if f1 { 22.0 } else { 7.0 };
                limit = min(limit, super::tyres::grip_limit(&t, prof, j, k, decel));
            }
            if v > limit + 0.6 {
                thr = 0.0;
                brk = max(brk, clamp((v - limit - 0.3) * 0.4, 0.0, 1.0));
            } else if v > limit - 1.2 {
                thr = min(thr, clamp((limit - v) * 0.5 + 0.35, 0.0, 1.0));
            }
        }
        c.thr += clamp(
            thr - c.thr,
            -h * if push { 40.0 } else { 12.0 },
            h * if push {
                999.0
            } else if inp.analog {
                20.0
            } else {
                6.0
            },
        );
        c.brk += clamp(
            brk - c.brk,
            -h * if push { 999.0 } else { 14.0 },
            h * if inp.analog { 20.0 } else { 8.0 },
        );
        if c.hold {
            c.thr = inp.thr;
        }
        c.boost = inp.boost;
        let z = &self.zone;
        let k = c.loc.i;
        c.aero_cmd = match inp.aero {
            1 => 1.0,
            0 => 0.0,
            _ => {
                if z[k] != 0.0
                    && c.brk < 0.02
                    && c.thr > 0.5
                    && z[t.idx(k as i64 + round(v * 0.35 / t.ds) as i64)] != 0.0
                {
                    1.0
                } else {
                    0.0
                }
            }
        };
        if c.brk > 0.05 {
            c.aero_cmd = 0.0;
        }
        // 후진
        let grid = self.phase == Phase::Grid;
        let p = &mut self.players[self.sw];
        if c.gear != -1 && v < 0.8 && inp.brk > 0.3 && inp.thr < 0.1 && !c.hold && !grid {
            p.rev_t += h;
            if p.rev_t > 0.22 {
                c.gear = -1;
            }
        } else if c.gear == -1 && inp.thr > 0.1 && v > -0.8 {
            c.gear = 1;
            p.rev_t = 0.0;
        } else {
            p.rev_t = 0.0;
        }
        if c.shifted != 0 {
            let d = c.shifted;
            c.shifted = 0;
            self.emit(EventKind::Shift { d });
        }
    }

    /// 스트레이트 모드를 열 수 있는 곳인지 (`aeroOk`).
    pub fn aero_ok(&self, id: usize) -> bool {
        self.car(id).is_some_and(|c| self.zone[c.loc.i] != 0.0)
    }

    /// 드리프트: 키를 누른 채 꺾으면 꺾은 만큼 뒤가 흐르고, 놓으면 접지력이 돌아온다.
    fn drift_in(&mut self, i: usize, h: f64, v: f64) {
        let inp = self.player().input;
        let id = self.cars[i].id;
        let grid = self.phase == Phase::Grid;
        let c = &mut self.cars[i];
        let sp = c.speed;
        let be = if sp > 4.0 {
            atan2(c.v_r, max(v, 0.5))
        } else {
            0.0
        };
        let on = inp.drift
            && c.d.hook.is_none()
            && c.gear > 0
            && !c.hold
            && !grid
            && !c.dead
            && !crate::physics::m::truthy(c.spec.cheat);
        let turn = inp.steer.abs() > 0.08;
        let tgt = if on {
            if turn || be.abs() > 0.1 {
                1.0
            } else {
                0.3
            }
        } else {
            0.0
        };
        let z = or(c.dz, 0.0);
        c.dz = z + clamp(
            tgt - z,
            -h * if be.abs() > 0.16 { 1.9 } else { 5.0 },
            h * 7.0,
        );
        if c.dz < 0.004 {
            c.dz = 0.0;
        }
        let mx = or(self.options.drift_a, 38.0) * PI / 180.0
            * if c.kind == VehicleId::F1 { 0.72 } else { 1.0 }
            * (1.0 - 0.4 * smooth(38.0, 75.0, sp));
        let want = if on { -inp.steer * mx } else { 0.0 };
        let d = or(c.d_b, 0.0);
        c.d_b = d + clamp(want - d, -h * 2.4, h * 2.4);
        // 점수: 속도 x 각도. 부딪히면 무효
        let a = be.abs() * 57.3;
        let f1 = c.kind == VehicleId::F1;
        let zdz = c.dz;
        let on_road = c.on_track.is_some_and(|n| n > 0);
        let curvy = f64::from(self.track.k[c.loc.i]).abs() > 0.0022;
        let hit = c.hit;
        let mut s = self.entries[i].ds.unwrap_or_default();
        let who = self.who(id);
        s.a = if sp > 6.0 && v > 0.0 { a } else { 0.0 };
        if sp > 8.0 && v > 2.0 && a > 9.0 && zdz > 0.2 && on_road {
            s.t += h;
            s.g = 1.1;
            if self.options.dboost {
                s.c = min(
                    3.0,
                    s.c + h
                        * clamp(a / if f1 { 22.0 } else { 30.0 }, 0.5, 1.3)
                        * if curvy { 1.0 } else { 0.4 },
                );
                let level = if s.c >= 2.7 {
                    3
                } else if s.c >= 1.6 {
                    2
                } else if s.c >= 0.7 {
                    1
                } else {
                    0
                };
                if level > s.l {
                    s.l = level;
                    self.emit_who(who, EventKind::DriftLevel { level });
                }
            }
            s.p += sp * min(a, 60.0) * h * (1.0 + min(3.0, (s.t / 2.0).floor()));
        } else if s.g > 0.0 {
            s.g -= h;
            if s.g <= 0.0 {
                if s.p > 400.0 {
                    let points = round(s.p / 10.0) * 10.0;
                    self.emit_who(who, EventKind::Drift { points });
                }
                s.p = 0.0;
                s.t = 0.0;
            }
        }
        if (s.l != 0 || s.c != 0.0) && (!inp.drift || !(s.g > 0.0) && a < 9.0) {
            if s.l != 0 {
                self.drift_fire(i, s.l as usize);
            }
            s.c = 0.0;
            s.l = 0;
        }
        if s.p > 0.0 && hit > 4.0 {
            if s.p > 400.0 {
                self.emit_who(who, EventKind::Drift { points: 0.0 });
            }
            s.p = 0.0;
            s.t = 0.0;
            s.g = 0.0;
            s.c = 0.0;
            s.l = 0;
        }
        self.entries[i].ds = Some(s);
    }

    /// 드리프트 보상: 모은 단계만큼 부스터 발사 (F1은 배터리도 충전).
    fn drift_fire(&mut self, i: usize, level: usize) {
        let c = &mut self.cars[i];
        c.nitro = [0.0, 1.0, 1.7, 2.5][level];
        c.nitro_l = level;
        c.vtop = if c.d.push.is_some() {
            1500.0 / 1.12
        } else {
            c.d.real.map_or(345.0, |r| r[2])
        };
        if c.spec.mgu > 0.0 {
            c.soc = min(c.spec.battery, c.soc + c.spec.battery * 0.08 * level as f64);
        }
        let id = c.id;
        let who = self.who(id);
        self.emit_who(who, EventKind::Nitro { level });
    }

    // ------------------------------------------------------------- 비행

    /// 스킬 키: 견인줄, 자율주행 토글, 비행.
    pub fn skill(&mut self) {
        let drive = self.player().mode == PlayerMode::Drive;
        let car = self.cur_car();
        if !drive {
            return;
        }
        let Some(i) = car else { return };
        if self.cars[i].d.hook.is_some() {
            self.hook_key(i);
            return;
        }
        let Some(fly) = self.cars[i].d.fly else {
            let ap = self.entries[i].ap.as_ref();
            if ap.is_some() || self.fsd_last != 0 {
                let level = if ap.is_some_and(|a| a.to != Some(0)) {
                    0
                } else {
                    self.fsd_last
                };
                self.fsd_set(i, level);
            }
            return;
        };
        let c = &self.cars[i];
        if c.air != 0 {
            if c.air == 1 && c.fly < fly.t - 0.8 {
                self.land(i);
            }
            return;
        }
        if self.phase != Phase::Race || c.hold {
            return self.msg("출발한 뒤에 날 수 있어요");
        }
        if c.dead || c.towed || c.wait_tow || c.kin {
            return self.msg("고장 난 차는 날 수 없어요");
        }
        if c.fly_cd > 0.0 {
            let m = format!("비행 충전 중이에요. {}초 남았습니다", c.fly_cd.ceil());
            return self.emit(EventKind::Msg(m));
        }
        let id = c.id;
        self.cars[i].takeoff();
        self.entries[i].flew = true;
        self.entries[i].ds = None;
        let who = self.who(id);
        self.emit_who(
            who,
            EventKind::Fly {
                stage: FlyStage::Takeoff,
            },
        );
    }

    /// 자동 착륙: `f_prof`에는 `lap_sim` 속도 프로파일을 넣는다.
    fn land(&mut self, i: usize) {
        let prof = self.player().prof.clone();
        let c = &mut self.cars[i];
        c.air = 2;
        c.fly = 0.0;
        c.f_prof = Some(prof);
        c.loc.i = self.track.nearest_index(c.p[0], c.p[2]);
        let id = c.id;
        let who = self.who(id);
        self.emit_who(
            who,
            EventKind::Fly {
                stage: FlyStage::Approach,
            },
        );
    }

    /// 비행 조작. 트랙에서 너무 멀어지면 저절로 속도를 줄이고 돌아온다.
    fn fly_in(&mut self, i: usize, h: f64) {
        let t = self.track.clone();
        let inp = self.player().input;
        let c = &mut self.cars[i];
        c.thr += clamp(or(inp.thr, 0.0) - c.thr, -h * 10.0, h * 10.0);
        c.brk += clamp(or(inp.brk, 0.0) - c.brk, -h * 10.0, h * 10.0);
        c.f_i.s += clamp(or(inp.steer, 0.0) - c.f_i.s, -h * 4.5, h * 4.5);
        c.steer += (c.f_i.s * 0.25 - c.steer) * min(1.0, h * 8.0);
        c.f_i.up = if inp.up { 1.0 } else { 0.0 };
        c.f_i.dn = if inp.dn { 1.0 } else { 0.0 };
        self.pl().us = 0.0;
        self.pl().rev_t = 0.0;
        if self.tk % 8 == 0 {
            let c = &mut self.cars[i];
            let j = t.nearest_index(c.p[0], c.p[2]);
            let dx = f64::from(t.px[j]) - c.p[0];
            let dz = f64::from(t.pz[j]) - c.p[2];
            let m = or(hypot(dx, dz), 1.0);
            self.fly_q.i = j;
            self.fly_q.tick = 0;
            c.fly_gh = Some(
                self.terrain
                    .ground(&t, c.p[0], c.p[2], c.p[1], &mut self.fly_q),
            );
            let out = -(c.v[0] * dx + c.v[2] * dz) / m;
            let e = &self.terrain;
            let (x, z) = (c.p[0] + c.v[0] * 1.5, c.p[2] + c.v[2] * 1.5);
            let ed = max(max(max(e.x0 - x, x - e.x1), e.z0 - z), z - e.z1) + 230.0;
            let off = if t.roam {
                0.0
            } else {
                (m + max(0.0, out) - 620.0) / 200.0
            };
            let target = clamp(max(ed / 170.0, off), 0.0, 1.0);
            c.f_i.k += (target - c.f_i.k) * 0.35;
            c.f_i.want = Some(atan2(dx, dz));
            if c.f_i.k > 0.5 && c.air == 1 && !(self.far_t > self.time) {
                self.far_t = self.time + 4.0;
                self.msg("트랙에서 멀어져 자동으로 돌아갑니다");
            }
        }
        let c = &mut self.cars[i];
        if c.f_i.k > 0.01 {
            // 원본은 2π 대신 6.28318을 쓴다
            #[allow(clippy::approx_constant)]
            let y =
                ((c.f_i.want.unwrap_or(f64::NAN) - c.f_y + PI) % 6.28318 + 6.28318) % 6.28318 - PI;
            c.f_i.hs = Some(clamp(-y * 1.6, -1.0, 1.0));
        } else {
            c.f_i.hs = Some(0.0);
        }
        if c.air == 1 {
            c.fly -= h;
            if c.fly <= 0.0 {
                self.land(i);
            }
        }
    }
}
