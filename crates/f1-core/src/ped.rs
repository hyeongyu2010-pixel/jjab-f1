//! 걷고 뛰고 점프하는 사람 (`ped.js`): 이동 물리와 상태.

use std::f64::consts::PI;

use crate::jsmath::{self, atan2, clamp, cos, exp, hypot, max, min, sin};
use crate::physics::{Car, Loc, TrackQuery};
use crate::terrain::{PitBuilding, Terrain};
use crate::track::Track;
use crate::vehicles::VehicleId;

/// 보행자가 묻는 지면과 벽. 지금의 구현은 `(&Track, &Terrain)` 하나다.
pub trait PedGround {
    type Road: TrackQuery;

    /// 방호벽과 피트월을 묻는 트랙.
    fn road(&self) -> &Self::Road;
    /// `G.ground(x, z, y, o)`: 높이 `y`에서 딛는 지면.
    fn ground(&self, x: f64, z: f64, y: f64, o: &mut Loc) -> f64;
    fn pit_building(&self) -> PitBuilding;
}

impl PedGround for (&Track, &Terrain) {
    type Road = Track;

    fn road(&self) -> &Track {
        self.0
    }
    fn ground(&self, x: f64, z: f64, y: f64, o: &mut Loc) -> f64 {
        self.1.ground(self.0, x, z, y, o)
    }
    fn pit_building(&self) -> PitBuilding {
        self.1.pit_b
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PedState {
    #[default]
    Ground,
    Air,
    Climb,
    Tumble,
    Getup,
    Enter,
    Exit,
    Seat,
}

/// 조작: 희망 방향(월드)과 버튼. `jump`는 처리하면 `false`로 바꾼다.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PedInput {
    pub x: f64,
    pub z: f64,
    pub run: bool,
    pub walk: bool,
    pub jump: bool,
    pub crouch: bool,
}

/// `World.emit`으로 가던 이벤트.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PedEvent {
    /// 차에 부딪혀 넘어짐.
    Bump {
        v: f64,
    },
    /// 발소리. `walking`이 아니면 착지음이다 (원본은 `ped`를 넣지 않는다).
    Step {
        k: u8,
        walking: bool,
    },
    Jump,
}

/// 담장 넘기.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ledge {
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub top: f64,
    pub t: f64,
    pub d: f64,
    pub d0: [f64; 2],
}

/// 벽 종류. 원본은 높이 값(0.98, 1.12, 99)으로 구분한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wall {
    Barrier,
    PitWall,
    Building,
}

impl Wall {
    pub fn height(self) -> f64 {
        match self {
            Wall::Barrier => 0.98,
            Wall::PitWall => 1.12,
            Wall::Building => 99.0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Ped {
    pub p: [f64; 3],
    pub v: [f64; 3],
    pub yaw: f64,
    pub state: PedState,
    pub t: f64,
    pub phase: f64,
    pub sp: f64,
    /// 지면 질의 객체 (`go`, `loc`).
    pub go: Loc,
    pub v_f: f64,
    pub hp: f64,
    pub crouch: f64,
    pub land: f64,
    pub lean: f64,
    pub spin: [f64; 3],
    pub rx: f64,
    pub helmet: bool,
    pub emote: String,
    /// 손을 들고 있는 남은 시간 (월드가 쓴다).
    pub hail: f64,
    /// 타거나 타려는 차.
    pub car: Option<usize>,
    pub air: f64,
    pub ledge: Option<Ledge>,
    /// 밟고 선 차의 `id`.
    pub on_car: Option<usize>,
    pub down_t: f64,
    /// 벽의 어느 쪽에 있는지 ([`Wall`] 순서).
    pub side: [Option<f64>; 3],
    pub sit: bool,
}

/// 한 주기(두 걸음)의 이동 거리.
pub fn stride_len(s: f64) -> f64 {
    if s < 0.1 {
        1.0
    } else if s < 2.0 {
        1.05 + s * 0.22
    } else {
        1.25 + s * 0.34
    }
}

impl Ped {
    pub fn new() -> Ped {
        Ped {
            hp: 1.0,
            ..Ped::default()
        }
    }

    /// `put(x, z, yaw, y = -1e3)`
    pub fn put<G: PedGround>(&mut self, g: &G, x: f64, z: f64, yaw: f64, y: Option<f64>) {
        let y = y.unwrap_or(-1e3);
        self.go.i = g.road().nearest_index(x, z);
        self.p = [x, y, z];
        let h = g.ground(x, z, y, &mut self.go);
        self.p[1] = h;
        self.yaw = yaw;
        self.v = [0.0; 3];
        self.state = PedState::Ground;
    }

    // 3.14, 6.283은 원본의 상수 그대로다
    #[allow(clippy::approx_constant)]
    pub fn step<'a, G: PedGround>(
        &mut self,
        dt: f64,
        g: &G,
        cars: impl IntoIterator<Item = &'a Car>,
        mut inp: Option<&mut PedInput>,
        ev: &mut Vec<PedEvent>,
    ) {
        self.t += dt;
        self.land = max(0.0, self.land - dt * 3.2);
        if matches!(
            self.state,
            PedState::Enter | PedState::Exit | PedState::Seat
        ) {
            return;
        }
        if self.state == PedState::Climb {
            let Some(l) = self.ledge.as_mut() else {
                return;
            };
            l.t += dt / l.d;
            let l = *l;
            let t = min(1.0, l.t);
            let a = min(1.0, t * 1.7);
            let b = clamp((t - 0.35) / 0.65, 0.0, 1.0);
            self.p[0] = l.a[0] + (l.b[0] - l.a[0]) * b;
            self.p[2] = l.a[2] + (l.b[2] - l.a[2]) * b;
            self.p[1] = l.a[1]
                + (l.top - l.a[1]) * sin(a * 1.57) * (1.0 - b)
                + ((l.b[1] - l.a[1]) * b
                    + (l.top - l.a[1]) * (1.0 - b) * 0.0
                    + sin(b * 3.14) * 0.5)
                    * (if b > 0.0 { 1.0 } else { 0.0 });
            if t >= 1.0 {
                self.state = PedState::Air;
                self.v = [l.d0[0] * 2.4, 0.0, l.d0[1] * 2.4];
            }
            return;
        }
        let mut ix = inp.as_deref().map_or(0.0, |i| i.x);
        let mut iz = inp.as_deref().map_or(0.0, |i| i.z);
        let il = hypot(ix, iz);
        if il > 1.0 {
            ix /= il;
            iz /= il;
        }
        let (x, z, y) = (self.p[0], self.p[2], self.p[1]);
        let mut gh = g.ground(x, z, y, &mut self.go);
        let mut on_car: Option<&Car> = None;
        // 원본은 `const v = this.v`를 잡아 두므로, 이 스텝에서 차에 치여
        // `knock`이 `this.v`를 새 배열로 바꾸면 남은 계산은 옛 속도를 쓴다
        let mut vel = self.v;
        let mut knocked = false;
        for c in cars {
            let dx = self.p[0] - c.p[0];
            let dz = self.p[2] - c.p[2];
            if dx * dx + dz * dz > 14.0 {
                continue;
            }
            let r = c.r;
            let lx = dx * r[0] + dz * r[6];
            let lz = dx * r[2] + dz * r[8];
            let hl = c.d.hl;
            let hw = c.d.hw + 0.22;
            let cz = c.d.cz;
            if lx.abs() > hw || (lz - cz).abs() > hl + 0.2 {
                continue;
            }
            let top = c.p[1]
                + if c.kind == VehicleId::F1 {
                    if (lz - 0.55).abs() < 0.9 && lx.abs() < 0.4 {
                        0.62
                    } else if lz < -1.0 {
                        0.12
                    } else {
                        0.28
                    }
                } else if c.kind == VehicleId::Gt {
                    if (lz - 0.25).abs() < 1.0 {
                        0.82
                    } else {
                        0.42
                    }
                } else if (lz - 0.2).abs() < 1.4 {
                    1.1
                } else {
                    0.5
                };
            if self.p[1] > top - 0.42 {
                if top > gh {
                    gh = top;
                    on_car = Some(c);
                }
                continue;
            }
            // 차에 부딪힘
            let vx = c.v[0] - vel[0];
            let vz = c.v[2] - vel[2];
            let px = hw - lx.abs();
            let pz = hl + 0.2 - (lz - cz).abs();
            let (nx, nz, pen) = if px < pz {
                let s = jsmath::or(jsmath::sign(lx), 1.0);
                (r[0] * s, r[6] * s, px)
            } else {
                let s = jsmath::or(jsmath::sign(lz - cz), 1.0);
                (r[2] * s, r[8] * s, pz)
            };
            self.p[0] += nx * pen;
            self.p[2] += nz * pen;
            let cl = vx * nx + vz * nz;
            if cl > 4.2 && self.state != PedState::Tumble {
                self.knock([
                    c.v[0] * 0.72 + nx * 2.0,
                    2.2 + min(7.0, cl * 0.13),
                    c.v[2] * 0.72 + nz * 2.0,
                ]);
                knocked = true;
                ev.push(PedEvent::Bump { v: cl });
            } else {
                let d = vel[0] * nx + vel[2] * nz;
                if d < 0.0 {
                    vel[0] -= nx * d;
                    vel[2] -= nz * d;
                }
            }
        }
        if !knocked {
            self.v = vel;
        }
        let grounded = self.p[1] <= gh + 0.04 && vel[1] <= 0.1;
        self.on_car = on_car.map(|c| c.id);
        if self.state == PedState::Tumble {
            vel[1] -= 9.81 * dt;
            self.p[0] += vel[0] * dt;
            self.p[1] += vel[1] * dt;
            self.p[2] += vel[2] * dt;
            let s = hypot(vel[0], vel[2]);
            self.rx += self.spin[0] * dt;
            if self.p[1] < gh + 0.18 {
                self.p[1] = gh + 0.18;
                if vel[1] < -1.5 {
                    vel[1] *= -0.28;
                } else {
                    vel[1] = 0.0;
                }
                let f = exp(-dt * 1.9);
                vel[0] *= f;
                vel[2] *= f;
                self.spin[0] = s * 1.5;
            }
            if !knocked {
                self.v = vel;
            }
            self.walls(g);
            if !knocked {
                vel = self.v;
            }
            if s < 1.1 && vel[1].abs() < 0.6 && self.p[1] < gh + 0.3 {
                self.down_t = jsmath::or(self.down_t, 0.0) + dt;
                self.spin[0] *= 0.8;
                self.rx += (jsmath::round((self.rx - 1.57) / 6.283) * 6.283 + 1.57 - self.rx)
                    * min(1.0, dt * 6.0);
                if self.down_t > 0.9 {
                    self.state = PedState::Getup;
                    self.t = 0.0;
                    self.down_t = 0.0;
                }
            }
            return;
        }
        if self.state == PedState::Getup {
            self.p[1] = gh;
            self.v = [0.0; 3];
            if self.t > 1.05 {
                self.state = PedState::Ground;
                self.rx = 0.0;
            }
            return;
        }
        let crouching = inp.as_deref().is_some_and(|i| i.crouch);
        self.crouch += ((if crouching { 1.0 } else { 0.0 }) - self.crouch) * min(1.0, dt * 9.0);
        let top_speed = if self.crouch > 0.5 {
            1.7
        } else if inp.as_deref().is_some_and(|i| i.run) {
            7.4
        } else if inp.as_deref().is_some_and(|i| i.walk) {
            1.5
        } else {
            3.6
        };
        let sf = if self.go.surf == 3 { 0.8 } else { 1.0 };
        let tx = ix * top_speed * sf;
        let tz = iz * top_speed * sf;
        let acc = if grounded {
            if il > 0.1 {
                13.0
            } else {
                17.0
            }
        } else {
            3.2
        };
        let dx = tx - self.v[0];
        let dz = tz - self.v[2];
        let dl = hypot(dx, dz);
        let k = if dl > acc * dt { acc * dt / dl } else { 1.0 };
        self.v[0] += dx * k;
        self.v[2] += dz * k;
        if grounded {
            if self.air > 0.32 {
                self.land = min(1.0, self.air * 0.9);
                if self.air > 1.25 {
                    self.knock([self.v[0], 1.0, self.v[2]]);
                    self.air = 0.0;
                    return;
                }
                ev.push(PedEvent::Step {
                    k: 2,
                    walking: false,
                });
            }
            self.air = 0.0;
            self.p[1] += (gh - self.p[1]) * min(1.0, dt * 22.0);
            if self.p[1] < gh {
                self.p[1] = gh;
            }
            self.v[1] = 0.0;
            self.state = PedState::Ground;
            if let Some(c) = on_car {
                self.p[0] += c.v[0] * dt;
                self.p[2] += c.v[2] * dt;
            }
            if let Some(i) = inp.as_deref_mut().filter(|i| i.jump) {
                if !self.vault(g, ev) {
                    self.v[1] = 4.75;
                    self.state = PedState::Air;
                    self.t = 0.0;
                    ev.push(PedEvent::Jump);
                }
                i.jump = false;
            }
        } else {
            self.air += dt;
            self.state = PedState::Air;
            self.v[1] -= 9.81 * dt;
            if let Some(i) = inp.filter(|i| i.jump) {
                if self.vault(g, ev) {
                    i.jump = false;
                }
            }
        }
        self.p[1] += self.v[1] * dt;
        if self.state == PedState::Air && self.p[1] < gh {
            self.p[1] = gh;
        }
        self.p[0] += self.v[0] * dt;
        self.p[2] += self.v[2] * dt;
        self.walls(g);
        self.sp = hypot(self.v[0], self.v[2]);
        if self.sp > 0.25 {
            let ty = atan2(-self.v[0], -self.v[2]);
            let d = ((ty - self.yaw + PI) % (2.0 * PI) + 2.0 * PI) % (2.0 * PI) - PI;
            let r = clamp(d * 11.0, -11.0, 11.0) * dt;
            self.yaw += r;
            self.lean +=
                (clamp(-r / dt * self.sp * 0.012, -0.3, 0.3) - self.lean) * min(1.0, dt * 8.0);
        } else {
            self.lean *= 0.9;
        }
        let st = stride_len(self.sp);
        let p0 = self.phase;
        self.phase = (self.phase + self.sp * dt / st) % 1.0;
        if grounded && self.sp > 0.5 && (p0 * 2.0).floor() != (self.phase * 2.0).floor() {
            ev.push(PedEvent::Step {
                k: u8::from(self.sp > 5.0),
                walking: true,
            });
        }
    }

    /// 넘어뜨린다.
    pub fn knock(&mut self, v: [f64; 3]) {
        self.v = v;
        self.state = PedState::Tumble;
        self.rx = 0.0;
        self.spin = [7.0 + hypot(v[0], v[2]) * 0.5, 0.0, 0.0];
        self.yaw = atan2(-v[0], -v[2]);
        self.down_t = 0.0;
        self.p[1] += 0.2;
    }

    /// 벽 목록 (`wallAt`): 벽까지의 부호 있는 거리와 종류.
    pub fn wall_at<G: PedGround>(&self, g: &G) -> [Option<(f64, Wall)>; 3] {
        let o = &self.go;
        let t = g.road();
        let left = o.d > 0.0;
        let i = o.i;
        let w = if left { t.wl(i) } else { t.wr(i) };
        let b = t.lerp_barrier(left, i, o.f);
        let pit = t.pit();
        let mut r = [None; 3];
        let s0 = if t.s(i) > t.len() / 2.0 {
            t.s(i) - t.len()
        } else {
            t.s(i)
        };
        let a = o.d.abs();
        let in_pit = left == (pit.side > 0.0) && s0 > pit.a && s0 < pit.b;
        let bd = g.pit_building();
        let in_building = left == (bd.side > 0.0) && s0 > bd.s0 && s0 < bd.s1;
        if !in_building {
            r[0] = Some((a - b, Wall::Barrier));
        }
        if in_pit {
            r[1] = Some((a - w - pit.off0, Wall::PitWall));
        }
        if in_building {
            r[2] = Some((a - b - bd.off - bd.dep, Wall::Building));
        }
        r
    }

    /// 방호벽과 피트월에 막힌다.
    pub fn walls<G: PedGround>(&mut self, g: &G) {
        let t = g.road();
        let y = self.p[1];
        t.locate(self.p[0], self.p[2], y, self.go.i, &mut self.go);
        if let Some(c) = t.open_city() {
            c.push_ped(&mut self.p, &mut self.v);
            return;
        }
        if self.go.d.abs() > 70.0 {
            return;
        }
        let l = if self.go.d > 0.0 { 1.0 } else { -1.0 };
        let nx = self.go.az * l; // 바깥 방향
        let nz = -self.go.ax * l;
        for (q, wall) in self.wall_at(g).into_iter().flatten() {
            let h = wall.height();
            let gy = self.go.h;
            if self.p[1] - gy > h - 0.2
                || wall == Wall::Building && self.p[1] - gy > g.pit_building().h - 1.0
            {
                continue;
            }
            let slot = wall as usize;
            let s = match self.side[slot] {
                Some(s) if q.abs() < 0.8 => s,
                _ => jsmath::sign(q),
            };
            if q.abs() < 0.42 || s * q < 0.42 && q.abs() < 0.8 {
                let pen = 0.42 * s - q;
                self.p[0] += nx * pen;
                self.p[2] += nz * pen;
                let d = (self.v[0] * nx + self.v[2] * nz) * s;
                if d < 0.0 {
                    self.v[0] -= nx * d * s;
                    self.v[2] -= nz * d * s;
                }
            }
            self.side[slot] = Some(s);
        }
    }

    /// 앞의 낮은 벽을 넘는다.
    fn vault<G: PedGround>(&mut self, g: &G, ev: &mut Vec<PedEvent>) -> bool {
        if g.road().open_city().is_some() {
            return false;
        }
        let l = if self.go.d > 0.0 { 1.0 } else { -1.0 };
        let nx = self.go.az * l;
        let nz = -self.go.ax * l;
        let fx = -sin(self.yaw);
        let fz = -cos(self.yaw);
        for (q, wall) in self.wall_at(g).into_iter().flatten() {
            if wall == Wall::Building || q.abs() > 1.15 {
                continue;
            }
            let s = -jsmath::sign(q);
            let f = (fx * nx + fz * nz) * s;
            if f < 0.35 {
                continue;
            }
            let mut hint = Loc {
                i: self.go.i,
                ..Loc::default()
            };
            let tx = self.p[0] + nx * s * (q.abs() + 0.62);
            let tz = self.p[2] + nz * s * (q.abs() + 0.62);
            let ty = g.ground(tx, tz, self.p[1], &mut hint);
            self.side = [None; 3];
            self.ledge = Some(Ledge {
                a: self.p,
                b: [tx, ty + 0.1, tz],
                top: self.p[1] + wall.height(),
                t: 0.0,
                d: 0.62,
                d0: [nx * s, nz * s],
            });
            self.state = PedState::Climb;
            ev.push(PedEvent::Jump);
            return true;
        }
        false
    }
}
