//! 견인차 (`tow.js`): 다가와서 → 후진 정차 → 적재함을 내리고 → 윈치로 끌어올려
//! → 피트로 옮긴 뒤 수리. 위치를 직접 정하는 연출이다.

use crate::jsmath::{clamp, cos, hypot, hypot3, max, min, or, round, sign, sin, smooth};
use crate::physics::{Car, DriverKind, TrackQuery};
use crate::vehicles::{base_spec, SpecPatch, TyreId, VehicleId};

const PY: f64 = 0.95;
const PZ: f64 = 3.0;
const SL: f64 = 2.3;
const TH: f64 = 0.304;
const T1: f64 = 1.15;
const DK: f64 = 0.1;

fn ease(t: f64) -> f64 {
    let t = clamp(t, 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn nrm(a: [f64; 3]) -> [f64; 3] {
    let l = or(hypot3(a[0], a[1], a[2]), 1.0);
    a.map(|v| v / l)
}

fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// 새 견인차를 만들 때의 spec (`{ ...SPEC, ...VEH.tow.spec }`)과 타이어.
pub fn tow_car_setup() -> (SpecPatch, TyreId) {
    (base_spec(VehicleId::Tow).to_patch(), TyreId::Hard)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TowEvent {
    Message(&'static str),
    /// 후진 경고음.
    Beep {
        p: [f64; 3],
    },
    /// 화면 전환 (피트로 이동).
    Cut,
}

/// 견인차가 월드에 요구하는 것.
pub trait TowHost {
    fn cars(&self) -> &[Car];
    fn cars_mut(&mut self) -> &mut [Car];
    /// `W.car`의 인덱스.
    fn player_car(&self) -> Option<usize>;
    /// [`tow_car_setup`]으로 차를 하나 만들고 인덱스를 돌려준다.
    fn add_tow_car(&mut self) -> usize;
    fn emit(&mut self, e: TowEvent);
    /// 피트로 옮긴 직후. 원본은 참가 차(`racer`)가 1500 m 넘게 앞으로 옮겨졌으면
    /// `raw -= (to > from)`, `valid = false`로 하고 `true`를 돌려주며, 항상
    /// `lastI`, `sec`을 새 위치로 맞춘다.
    fn moved_to_pit(&mut self, car: usize, from: usize, to: usize, forward_m: f64) -> bool;
    /// 견인 중 수리를 마쳤다 (`c.out = false`).
    fn repaired(&mut self, car: usize);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TowPhase {
    Come,
    Back,
    Ready,
    Hook,
    Winch,
    Level,
    Go,
    Fade,
    Park,
    Lower,
    Off,
    Leave,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Pose {
    g: [f64; 3],
    f: [f64; 3],
    u: [f64; 3],
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct OnDeck {
    pose: Pose,
    nose: [f64; 2],
}

/// 내려놓은 차를 바닥에 바르게 세운다. 적재함 뒤로 이은 평면이 굽은 길의 땅과
/// 어긋나거나 차가 거꾸로 실렸을 때만 옮긴다 (그 밖에는 원본 그대로).
fn set_down<T: TrackQuery + ?Sized>(c: &mut Car, track: &T, backwards: bool) {
    let mut o = c.loc;
    track.locate(c.p[0], c.p[2], c.p[1], o.i, &mut o);
    track.surface(&mut o);
    let h = c.hcg();
    let off = c.p[1] - c.r[4] * h - o.h;
    if off.abs() < 0.1 && !backwards {
        return;
    }
    let n = [o.nx, o.ny, o.nz];
    let t = [o.ax, o.sl, o.az];
    let along = t[0] * n[0] + t[1] * n[1] + t[2] * n[2];
    let f = nrm([0, 1, 2].map(|i| t[i] - n[i] * along));
    let r = nrm(cross(f, n));
    let foot = [c.p[0] - c.r[1] * h, o.h, c.p[2] - c.r[7] * h];
    c.from_axes(r, n, f.map(|v| -v));
    c.rotm();
    c.p = [0, 1, 2].map(|i| foot[i] + n[i] * h);
    c.v = [0.0; 3];
    c.w = [0.0; 3];
    (c.v_f, c.v_r, c.speed) = (0.0, 0.0, 0.0);
    c.loc = o;
}

/// 견인 한 건. 차는 [`TowHost::cars`]의 인덱스로 가리킨다.
#[derive(Debug, Clone, PartialEq)]
pub struct Tow {
    /// 끌려가는 차.
    pub c: usize,
    /// 견인차.
    pub v: usize,
    pub fade: f64,
    /// 윈치 줄의 두 끝.
    pub cable: Option<[[f64; 3]; 2]>,
    pub i0: f64,
    pub cd: f64,
    pub pd: f64,
    pub half: f64,
    /// 차 기준 앞뒤 거리 (`S`).
    pub s: f64,
    /// 좌우 위치 (`D`).
    pub dd: f64,
    /// 적재함 기울기 0..1.
    pub b: f64,
    pub vel: f64,
    pub k: TowPhase,
    pub t: f64,
    pub base: [f64; 3],
    pub f: [f64; 3],
    pub u: [f64; 3],
    pub fast: bool,
    pub pit: bool,
    pub redo: bool,
    h0: f64,
    roll: f64,
    cp: Option<[f64; 3]>,
    bp: f64,
    flip: bool,
    from: Pose,
    t0: f64,
    te: f64,
    lq: Option<f64>,
    fx: f64,
}

impl Tow {
    /// `c`번 차를 데리러 간다.
    pub fn new<T: TrackQuery + ?Sized, H: TowHost>(w: &mut H, track: &T, c: usize) -> Tow {
        let player = w.player_car();
        let found = w.cars().iter().enumerate().position(|(i, q)| {
            q.kind == VehicleId::Tow && Some(i) != player && q.driver == DriverKind::None && !q.far
        });
        let v = match found {
            Some(v) => v,
            None => w.add_tow_car(),
        };
        let truck = &mut w.cars_mut()[v];
        truck.kin = true;
        truck.repair();
        truck.parked = false;
        truck.asleep = false;
        truck.lit = true;
        let car = &w.cars()[c];
        let i = car.loc.i;
        let cd = clamp(car.loc.d, -(track.br(i) - 2.0), track.bl(i) - 2.0);
        let pd = cd - or(sign(cd), 1.0) * 3.7;
        let mut tow = Tow {
            c,
            v,
            fade: 0.0,
            cable: None,
            i0: car.loc.i as f64 + or(car.loc.f, 0.0),
            cd,
            pd,
            half: car.d.hl + 0.4,
            s: -135.0,
            dd: pd,
            b: 0.0,
            vel: 20.0,
            k: TowPhase::Come,
            t: 0.0,
            base: [0.0; 3],
            f: [0.0; 3],
            u: [0.0; 3],
            fast: false,
            pit: false,
            redo: false,
            // 원본은 첫 `pose`에서 `h0`가 undefined라 견인차 바퀴의 `rot`이 NaN이
            // 된다. 화면에만 쓰는 값이라 0으로 둔다.
            h0: 0.0,
            roll: 0.0,
            cp: None,
            bp: 0.0,
            flip: false,
            from: Pose::default(),
            t0: 0.0,
            te: 0.0,
            lq: None,
            fx: 0.0,
        };
        tow.go(TowPhase::Come);
        tow.pose(w, track, 0.0, 0.0);
        w.cars_mut()[c].wait_tow = true;
        tow
    }

    fn go(&mut self, k: TowPhase) {
        self.k = k;
        self.t = 0.0;
    }

    /// `s`, `dd`로 트럭 자세를 계산한다.
    fn pose<T: TrackQuery + ?Sized, H: TowHost>(
        &mut self,
        w: &mut H,
        track: &T,
        vel: f64,
        slope: f64,
    ) {
        let n = track.n() as f64;
        let fi = ((self.i0 + self.s / track.ds()) % n + n) % n;
        let o = track.at(fi, self.dd);
        let a = nrm([o.ax, o.sl, o.az]);
        let u0 = [o.nx, o.ny, o.nz];
        let l = [o.az, 0.0, -o.ax];
        let f = nrm([a[0] + l[0] * slope, a[1], a[2] + l[2] * slope]);
        let v = self.v;
        self.set(w, track, v, [o.x, o.y, o.z], f, u0, vel);
        let truck = &mut w.cars_mut()[v];
        truck.bed_a = TH * self.b;
        truck.bed_z = SL * self.b;
        self.base = [o.x, o.y, o.z];
        self.f = f;
        self.u = u0;
    }

    #[allow(clippy::too_many_arguments)]
    fn set<T: TrackQuery + ?Sized, H: TowHost>(
        &mut self,
        w: &mut H,
        track: &T,
        car: usize,
        g: [f64; 3],
        f: [f64; 3],
        u: [f64; 3],
        vel: f64,
    ) {
        let is_truck = car == self.v;
        let c = &mut w.cars_mut()[car];
        let r = nrm(cross(f, u));
        let up = nrm(cross(r, f));
        let h = c.hcg();
        c.from_axes(r, up, [-f[0], -f[1], -f[2]]);
        c.rotm();
        c.p = [g[0] + up[0] * h, g[1] + up[1] * h, g[2] + up[2] * h];
        c.v = [f[0] * vel, f[1] * vel, f[2] * vel];
        c.w = [0.0; 3];
        c.v_f = vel;
        c.v_r = 0.0;
        c.speed = vel.abs();
        c.hit = 0.0;
        c.g_lat = 0.0;
        c.g_lon = 0.0;
        c.thr = 0.0;
        c.steer = 0.0;
        c.scrape = 0.0;
        let (rw, sag_f, sag_r) = (c.d.rw, c.sag_f, c.sag_r);
        for wh in &mut c.wh {
            wh.x = if wh.front { sag_f } else { sag_r };
            wh.fz = 2000.0;
            wh.slip = 0.0;
            if is_truck {
                wh.om = vel / rw;
                wh.rot += wh.om * self.h0;
            } else if or(self.roll, 0.0) != 0.0 {
                wh.rot += self.roll / rw;
            }
        }
        track.locate(c.p[0], c.p[2], c.p[1], c.loc.i, &mut c.loc);
        c.loc.h = g[1];
    }

    fn at(&self, y: f64, z: f64) -> [f64; 3] {
        let (b, u, f) = (self.base, self.u, self.f);
        [
            b[0] + u[0] * y - f[0] * z,
            b[1] + u[1] * y - f[1] * z,
            b[2] + u[2] * y - f[2] * z,
        ]
    }

    fn deck(&self, t: f64) -> [f64; 2] {
        let a = TH * self.b;
        let s = sin(a);
        let k = cos(a);
        let l = SL * self.b + t;
        [PY + DK * k - l * s, PZ + DK * s + l * k]
    }

    fn path(&self, t: f64) -> [f64; 2] {
        if t <= T1 {
            return self.deck(t);
        }
        let e = self.deck(T1);
        [max(0.0, e[0] * (1.0 - (t - T1) / 0.5)), e[1] + t - T1]
    }

    /// 적재함 위 위치 `t`에 차를 올려놓은 자세.
    fn car_at(&self, c: &Car, t: f64) -> OnDeck {
        let fl = self.flip;
        let a1 = if fl { c.d.b } else { c.d.a };
        let a2 = if fl { c.d.a } else { c.d.b };
        let p = self.path(t - a1);
        let q = self.path(t + a2);
        let l = hypot(p[0] - q[0], p[1] - q[1]);
        let dy = (p[0] - q[0]) / l;
        let dz = (p[1] - q[1]) / l;
        let mm = [q[0] + dy * a2, q[1] + dz * a2];
        let (u, f) = (self.u, self.f);
        let dir = nrm([0, 1, 2].map(|i| u[i] * dy - f[i] * dz));
        let g = self.at(mm[0], mm[1]);
        let s = if fl { -1.0 } else { 1.0 };
        let nn = nrm([0, 1, 2].map(|i| u[i] * -dz - f[i] * dy));
        OnDeck {
            pose: Pose {
                g,
                f: dir.map(|v| v * s),
                u: nn,
            },
            nose: self.path(t - c.d.hl + 0.3),
        }
    }

    fn put<T: TrackQuery + ?Sized, H: TowHost>(&mut self, w: &mut H, track: &T, t: f64) {
        let k = self.car_at(&w.cars()[self.c], t);
        let vel = w.cars()[self.v].v_f;
        self.set(w, track, self.c, k.pose.g, k.pose.f, k.pose.u, vel);
        self.cable = if matches!(self.k, TowPhase::Go | TowPhase::Fade) {
            None
        } else {
            Some([self.at(1.42, -1.5), self.at(k.nose[0] + 0.32, k.nose[1])])
        };
    }

    /// 연출을 건너뛰거나 빠르게 한다.
    pub fn skip(&mut self) {
        if self.k == TowPhase::Fade || self.pit {
            return;
        }
        match self.k {
            TowPhase::Come => {
                self.s = max(self.s, 6.0);
                self.vel = 4.0;
                self.dd = self.cd;
            }
            TowPhase::Go => self.go(TowPhase::Fade),
            _ => self.fast = true,
        }
    }

    /// 피트에서 빈 자리: (샘플, 횡위치).
    fn spot<T: TrackQuery + ?Sized, H: TowHost>(&self, w: &H, track: &T) -> (usize, f64) {
        let pit = track.pit();
        let wd = |i| {
            if pit.side > 0.0 {
                track.wl(i)
            } else {
                track.wr(i)
            }
        };
        let wrap = |s: f64| {
            if s > track.len() / 2.0 {
                s - track.len()
            } else {
                s
            }
        };
        let s0 = wrap(track.s(w.cars()[self.v].loc.i));
        let mut s = if s0 > pit.a + 15.0 && s0 < pit.b - 45.0 {
            s0 + 18.0
        } else {
            -70.0
        };
        for _ in 0..14 {
            let i = track.idx(round(s / track.ds()) as i64);
            let d = pit.side * (wd(i) + pit.off0 + 3.4);
            let o = track.at(i as f64, d);
            let busy = w.cars().iter().enumerate().any(|(q, car)| {
                q != self.c && q != self.v && hypot(car.p[0] - o.x, car.p[2] - o.z) < 9.0
            });
            if !busy {
                return (i, d);
            }
            s += 10.0;
        }
        let i = track.idx(round(-70.0 / track.ds()) as i64);
        (i, pit.side * (wd(i) + pit.off0 + 3.4))
    }

    /// 게임 틱마다. 끝나면 `true`.
    pub fn step<T: TrackQuery + ?Sized, H: TowHost>(
        &mut self,
        w: &mut H,
        track: &T,
        mut h: f64,
    ) -> bool {
        self.h0 = h;
        if self.fast {
            h *= 5.0;
        }
        self.t += h;
        self.roll = 0.0;
        let t = self.t;
        match self.k {
            TowPhase::Come => {
                let car = &w.cars()[self.c];
                let cp = *self.cp.get_or_insert(car.p);
                if hypot(car.p[0] - cp[0], car.p[2] - cp[2]) > 7.0 {
                    self.cp = Some(car.p);
                    self.i0 = car.loc.i as f64 + or(car.loc.f, 0.0);
                    let i = car.loc.i;
                    self.cd = clamp(car.loc.d, -(track.br(i) - 2.0), track.bl(i) - 2.0);
                    self.pd = self.cd - or(sign(self.cd), 1.0) * 3.7;
                    self.s = min(self.s, -30.0);
                }
                let end = 26.0;
                let vm = min(27.0, max(0.2, 2.0 * 4.2 * (end - self.s)).sqrt());
                self.vel += clamp(vm - self.vel, -12.0 * h, 5.0 * h);
                self.s += self.vel * h;
                let k = smooth(5.0, 23.0, self.s);
                let d0 = self.dd;
                self.dd = self.pd + (self.cd - self.pd) * k;
                let slope = clamp((self.dd - d0) / max(0.02, self.vel * h), -0.4, 0.4);
                self.pose(w, track, self.vel, slope);
                if self.s > end - 0.25 {
                    self.go(TowPhase::Back);
                    w.emit(TowEvent::Message("견인차 도착"));
                }
            }
            TowPhase::Back => {
                let end = 3.0 + 3.45 + self.half + 1.1;
                self.vel = -min(
                    min(2.6, 0.5 + t * 2.0),
                    max(0.02, 2.0 * (self.s - end)).sqrt(),
                );
                self.s += self.vel * h;
                self.dd = self.cd;
                self.pose(w, track, self.vel, 0.0);
                self.bp = or(self.bp, 0.0) + h;
                if self.bp > 0.75 {
                    self.bp = 0.0;
                    let p = w.cars()[self.v].p;
                    w.emit(TowEvent::Beep { p });
                }
                if self.s < end + 0.05 {
                    self.vel = 0.0;
                    self.go(TowPhase::Ready);
                }
            }
            TowPhase::Ready => {
                self.b = ease(t / 1.4);
                self.pose(w, track, 0.0, 0.0);
                if t > 1.5 {
                    let car = &mut w.cars_mut()[self.c];
                    let r = car.r;
                    let f = [-r[2], -r[5], -r[8]];
                    self.flip = f[0] * self.f[0] + f[2] * self.f[2] < 0.0;
                    let hcg = car.hcg();
                    self.from = Pose {
                        g: [
                            car.p[0] - r[1] * hcg,
                            car.p[1] - r[4] * hcg,
                            car.p[2] - r[7] * hcg,
                        ],
                        f,
                        u: [r[1], r[4], r[7]],
                    };
                    car.towed = true;
                    self.t0 = T1 + car.d.hl + 1.0;
                    self.go(TowPhase::Hook);
                }
            }
            TowPhase::Hook => {
                let q = ease(t / 2.4);
                let k = self.car_at(&w.cars()[self.c], self.t0);
                let a = self.from;
                self.pose(w, track, 0.0, 0.0);
                self.set(
                    w,
                    track,
                    self.c,
                    mix(a.g, k.pose.g, q),
                    nrm(mix(a.f, k.pose.f, q)),
                    nrm(mix(a.u, k.pose.u, q)),
                    0.0,
                );
                self.cable = Some([self.at(1.42, -1.5), self.at(k.nose[0] + 0.32, k.nose[1])]);
                if t > 2.4 {
                    self.go(TowPhase::Winch);
                }
            }
            TowPhase::Winch => {
                let car = &w.cars()[self.c];
                let e = -1.8
                    + if self.flip {
                        car.d.b - car.d.a
                    } else {
                        car.d.a - car.d.b
                    } * -0.5;
                let q = self.t0 + (e - self.t0) * ease(t / 4.6);
                self.roll = self.lq.map_or(0.0, |lq| lq - q) * if self.flip { -1.0 } else { 1.0 };
                self.lq = Some(q);
                self.pose(w, track, 0.0, 0.0);
                self.put(w, track, q);
                self.te = q;
                if t > 4.6 {
                    self.go(TowPhase::Level);
                }
            }
            TowPhase::Level => {
                self.b = 1.0 - ease(t / 1.4);
                self.pose(w, track, 0.0, 0.0);
                self.put(w, track, self.te);
                if t > 1.5 {
                    self.go(TowPhase::Go);
                    self.vel = 0.0;
                    self.fast = false;
                }
            }
            TowPhase::Go | TowPhase::Fade => {
                self.vel = min(22.0, self.vel + 3.4 * h);
                self.s += self.vel * h;
                let i = track.idx((self.i0 + self.s / track.ds()).floor() as i64);
                let sd = or(sign(self.cd), 1.0);
                let g = sd * ((if sd > 0.0 { track.wl(i) } else { track.wr(i) }) - 1.9);
                let d0 = self.dd;
                self.dd += clamp(g - self.dd, -1.6 * h, 1.6 * h) * min(1.0, self.vel / 6.0);
                let slope = clamp((self.dd - d0) / max(0.02, self.vel * h), -0.3, 0.3);
                self.pose(w, track, self.vel, slope);
                self.put(w, track, self.te);
                if self.k == TowPhase::Go && t > 7.0 {
                    self.go(TowPhase::Fade);
                }
                if self.k == TowPhase::Fade {
                    self.fade = clamp(self.t / 0.55, 0.0, 1.0);
                    if self.t > 0.7 {
                        self.arrive(w, track);
                    }
                }
            }
            TowPhase::Park => {
                self.fade = max(0.0, 1.0 - t / 0.6);
                self.vel = max(0.0, min(self.vel, max(0.0, 2.0 * 3.2 * -self.s).sqrt()));
                self.s += self.vel * h;
                self.pose(w, track, self.vel, 0.0);
                self.put(w, track, self.te);
                if self.s > -0.08 || t > 9.0 {
                    self.vel = 0.0;
                    self.go(TowPhase::Lower);
                }
            }
            TowPhase::Lower => {
                self.fade = 0.0;
                self.b = ease(t / 1.4);
                self.pose(w, track, 0.0, 0.0);
                self.put(w, track, self.te);
                if t > 1.5 {
                    self.go(TowPhase::Off);
                }
            }
            TowPhase::Off => {
                let e = T1 + w.cars()[self.c].d.hl + 0.9;
                let q = self.te + (e - self.te) * ease(t / 3.4);
                self.roll = (self.lq.unwrap_or(f64::NAN) - q) * if self.flip { -1.0 } else { 1.0 };
                self.lq = Some(q);
                self.pose(w, track, 0.0, 0.0);
                self.put(w, track, q);
                if t > 3.5 {
                    self.cable = None;
                    let car = &mut w.cars_mut()[self.c];
                    car.towed = false;
                    car.wait_tow = false;
                    car.thr = 0.0;
                    car.brk = 1.0;
                    car.gear = 1;
                    for wh in &mut car.wh {
                        wh.om = 0.0;
                        wh.sx = 0.0;
                        wh.sy = 0.0;
                    }
                    set_down(car, track, self.flip);
                    self.go(TowPhase::Leave);
                    self.vel = 0.0;
                    w.emit(TowEvent::Message("피트 도착. 정비를 시작합니다"));
                }
            }
            TowPhase::Leave => {
                self.b = 1.0 - ease(t / 1.4);
                if t > 1.5 {
                    self.vel = min(
                        min(8.0, self.vel + 2.2 * h),
                        max(0.05, 2.0 * 2.2 * (46.0 - self.s)).sqrt(),
                    );
                    self.s += self.vel * h;
                }
                self.pose(w, track, self.vel, 0.0);
                let car = &w.cars()[self.c];
                if car.damage > 0.02 || car.lost.contains(&true) {
                    self.fx = or(self.fx, 0.0) + h;
                    if self.fx > 3.4 && Some(self.c) != w.player_car() {
                        let car = &mut w.cars_mut()[self.c];
                        car.repair();
                        for wh in &mut car.wh {
                            wh.wear = 0.0;
                        }
                        w.repaired(self.c);
                    }
                }
                if self.s > 45.6 || t > 16.0 {
                    self.vel = 0.0;
                    self.pose(w, track, 0.0, 0.0);
                    let truck = &mut w.cars_mut()[self.v];
                    truck.kin = false;
                    truck.lit = false;
                    truck.parked = true;
                    truck.brk = 1.0;
                    for wh in &mut truck.wh {
                        wh.om = 0.0;
                    }
                    return true;
                }
            }
        }
        false
    }

    /// 화면이 어두운 동안 피트로 이동.
    fn arrive<T: TrackQuery + ?Sized, H: TowHost>(&mut self, w: &mut H, track: &T) {
        let n = track.n();
        let (qi, qd) = self.spot(w, track);
        let i0 = w.cars()[self.c].loc.i;
        let fw = ((qi + n - i0) % n) as f64 * track.ds();
        self.i0 = qi as f64;
        // 피트는 멀 수 있으므로 위치를 처음부터 알려 준다
        w.cars_mut()[self.c].loc.i = qi;
        w.cars_mut()[self.v].loc.i = qi;
        self.s = -13.0;
        self.dd = qd;
        self.cd = qd;
        self.pd = qd;
        self.vel = 8.0;
        self.pit = true;
        self.go(TowPhase::Park);
        self.pose(w, track, 8.0, 0.0);
        self.put(w, track, self.te);
        if w.moved_to_pit(self.c, i0, qi, fw) {
            self.redo = true;
        }
        w.emit(TowEvent::Cut);
    }
}
