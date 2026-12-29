//! `main.js` `camera(dt)`: chase, far chase, hood, cockpit, bumper and TV
//! cameras, the free orbit, look back, and the walking camera. All smoothing,
//! field of view and shake constants are the original's.

use f1_core::jsmath;
use f1_core::ped::{Ped, PedState};
use f1_core::physics::Car;
use f1_core::track::{Loc, Track};
use f1_core::vehicles::VehicleId;
use f1_core::world::{PlayerMode, World};
use f1_render::glam::{DVec3, Vec3};
use f1_render::{Camera, View};

/// Number of driving cameras (`cam`).
pub const MODES: u32 = 6;
pub const COCKPIT: u32 = 3;
const TV: u32 = 5;

/// The player's orbit around the subject (drag, wheel, right stick).
#[derive(Clone, Copy, Debug)]
pub struct Orbit {
    pub yaw: f64,
    pub pitch: f64,
    /// Seconds since it was last moved.
    pub t: f64,
    pub dist: f64,
}

impl Default for Orbit {
    fn default() -> Self {
        Self {
            yaw: 0.,
            pitch: 0.12,
            t: 9.,
            dist: 3.4,
        }
    }
}

impl Orbit {
    /// Pointer drag, in CSS pixels.
    pub fn drag(&mut self, dx: f64, dy: f64) {
        self.yaw -= dx * 0.0034;
        self.pitch = (self.pitch + dy * 0.0028).clamp(-0.9, 1.25);
        self.t = 0.;
    }

    pub fn wheel(&mut self, delta: f64) {
        self.dist = (self.dist * (1. + delta.signum() * 0.1)).clamp(1.3, 9.);
    }

    /// Right stick, -1..1.
    pub fn stick(&mut self, x: f64, y: f64, dt: f64, driving: bool) {
        if driving {
            if x.abs() > 0.05 {
                self.yaw -= x * dt * 2.4;
                self.t = 0.;
            }
        } else if x != 0. || y != 0. {
            self.yaw -= x * dt * 2.8;
            self.pitch = (self.pitch + y * dt * 2.).clamp(-0.9, 1.25);
            self.t = 0.;
        }
    }
}

#[derive(Clone, Copy)]
struct Chase {
    y: f64,
    d: f64,
    h: f64,
}

struct TvPost {
    i: usize,
    p: DVec3,
}

/// What [`Rig::update`] needs besides the world.
pub struct Input<'a> {
    pub dt: f64,
    /// Which player, 0 or 1.
    pub player: usize,
    pub look_back: bool,
    /// The pointer is held (no automatic recentering).
    pub dragging: bool,
    /// Where the cockpit camera sits in the car (the model's eye).
    pub eye: [f64; 3],
    /// Vertex shake source, uniform in -0.5..0.5.
    pub random: &'a mut dyn FnMut() -> f64,
}

pub struct Rig {
    pub mode: u32,
    pub orbit: Orbit,
    fov: f64,
    /// Camera shake from events, fades out.
    pub shake: f64,
    /// 0..1: raised over the police cars behind the player.
    over: f64,
    cut: bool,
    chase: Option<Chase>,
    tv: Option<TvPost>,
    tv_look: Option<DVec3>,
    gx: f64,
    gz: f64,
    foot: Option<DVec3>,
    ground: Loc,
}

impl Default for Rig {
    fn default() -> Self {
        Self {
            mode: 0,
            orbit: Orbit::default(),
            fov: 62.,
            shake: 0.,
            over: 0.,
            cut: true,
            chase: None,
            tv: None,
            tv_look: None,
            gx: 0.,
            gz: 0.,
            foot: None,
            ground: Loc::default(),
        }
    }
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// A car frame point, `y` measured from the ground under the CG.
fn car_point(c: &Car, x: f64, y: f64, z: f64) -> DVec3 {
    let r = &c.r;
    DVec3::new(
        c.p[0] + r[0] * x + r[1] * y + r[2] * z,
        c.p[1] - c.hcg() * r[4] + r[3] * x + r[4] * y + r[5] * z,
        c.p[2] + r[6] * x + r[7] * y + r[8] * z,
    )
}

impl Rig {
    /// The next update jumps: no motion blur, no field of view easing.
    pub fn cut(&mut self) {
        self.cut = true;
        self.chase = None;
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// `cam` pressed. Split screen skips the cockpit.
    pub fn next(&mut self, split: bool) {
        self.mode = (self.mode + 1) % MODES;
        if split && self.mode == COCKPIT {
            self.mode += 1;
        }
        self.cut();
    }

    /// Whether the view is from the driver's seat.
    pub fn inside(&self, world: &World, player: usize) -> bool {
        world.players[player].mode == PlayerMode::Drive && self.mode == COCKPIT
    }

    /// The camera for this frame.
    pub fn update(&mut self, world: &World, input: Input<'_>) -> View {
        let dt = input.dt;
        self.orbit.t += dt;
        self.shake = (self.shake - dt * 2.2).max(0.);
        let mut camera = Camera::default();
        let mut dof = None;
        let mut fov = 62.;
        let player = &world.players[input.player];
        let car = player.car.and_then(|id| world.car(id));
        let on_foot = player.mode == PlayerMode::Foot || player.tr.is_some();
        let ped = player.ped.as_ref().filter(|_| on_foot);
        let track = &*world.track;
        if let Some(person) = ped {
            let p = &person.ped;
            let h = if matches!(p.state, PedState::Tumble | PedState::Getup) {
                0.7
            } else {
                1.5 - p.crouch * 0.4
            };
            let target = DVec3::new(p.p[0], p.p[1] + h, p.p[2]);
            let ride = world.lift.filter(|l| l.who == input.player);
            if let Some(v) = ride.and(track.city.as_ref()).and_then(|c| c.tower()) {
                // turn to the coast and downtown, so that one steps out towards them
                let [x, z] = v.turn(0.85, -0.53);
                let by = (jsmath::atan2(x, z) - self.orbit.yaw + std::f64::consts::PI)
                    .rem_euclid(std::f64::consts::TAU)
                    - std::f64::consts::PI;
                self.orbit.yaw += by * (dt * 2.5).min(1.);
                if ride.is_some_and(|l| l.up) {
                    self.orbit.pitch += (0.34 - self.orbit.pitch) * (dt * 0.5).min(1.);
                }
            }
            let at = match self.foot {
                Some(f) if ride.is_none() && f.distance(target) < 12. => {
                    f.lerp(target, (dt * 16.).min(1.))
                }
                _ => target,
            };
            self.foot = Some(at);
            let (y, cp, dist) = (
                self.orbit.yaw,
                jsmath::cos(self.orbit.pitch),
                self.orbit.dist,
            );
            let dir = DVec3::new(
                jsmath::sin(y) * cp,
                jsmath::sin(self.orbit.pitch),
                jsmath::cos(y) * cp,
            );
            let side = DVec3::new(jsmath::cos(y), 0., -jsmath::sin(y));
            let mut a = at + dir * dist + side * 0.38;
            self.ground.i = p.go.i;
            let gh = world.terrain.ground(track, a.x, a.z, a.y, &mut self.ground) + 0.22;
            a.y = a.y.max(gh);
            camera.position = a;
            camera.target = at + side * 0.38;
            fov = 58. + (p.sp - 4.).clamp(0., 4.) * 1.6;
            self.chase = None;
        } else if let Some(c) = car {
            let r = &c.r;
            let f1 = c.kind == VehicleId::F1;
            let sp = c.speed;
            let mode = self.mode;
            if self.orbit.t > 1.4 && !input.dragging {
                let k = (-dt * 4.).exp();
                if player.mode == PlayerMode::Drive {
                    self.orbit.yaw = if self.orbit.yaw.abs() > 6. {
                        0.
                    } else {
                        self.orbit.yaw * k
                    };
                    self.orbit.pitch = 0.12 + (self.orbit.pitch - 0.12) * k;
                }
            }
            let oy = self.orbit.yaw
                + if input.look_back {
                    std::f64::consts::PI
                } else {
                    0.
                };
            let op = self.orbit.pitch - 0.12;
            let mut jitter = |k: f64| (input.random)() * k;
            if mode <= 1 {
                let far = if mode == 1 { 1.45 } else { 1. } * if c.air != 0 { 1.3 } else { 1. };
                let off = match c.kind.key() {
                    "dune" => Some((6.7, 2.25)),
                    "monster" => Some((9.2, 3.5)),
                    "rally" => Some((6., 1.95)),
                    "van" => Some((6.8, 2.4)),
                    "bus" => Some((12.5, 4.2)),
                    "truck" => Some((9.2, 3.5)),
                    _ => None,
                };
                let hook = c.d.hook.is_some();
                let (d0, h0) = off.unwrap_or(if f1 {
                    (5.5, 1.42)
                } else if hook {
                    (7.4, 2.5)
                } else {
                    (5.7, 1.75)
                });
                let (dist, height) = (d0 * far, h0 * far);
                let forward = DVec3::new(-r[2], 0., -r[8]).normalize_or_zero();
                let velocity = DVec3::new(c.v[0], 0., c.v[2]);
                let mut d = forward;
                if sp > 8. && c.v_f > 0. {
                    d = d
                        .lerp(velocity.normalize_or_zero(), 0.42)
                        .normalize_or_zero();
                }
                let ya = jsmath::atan2(-d.x, -d.z);
                let mut q = self.chase.unwrap_or(Chase {
                    y: ya,
                    d: dist,
                    h: c.p[1],
                });
                let turn = (ya - q.y + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
                    - std::f64::consts::PI;
                q.y += turn * (dt * (5.5 + sp * 0.05)).min(1.);
                q.d += (dist * (1. + c.g_lon.clamp(-3., 2.) * 0.035 + sp * 0.0012) - q.d)
                    * (dt * 5.).min(1.);
                q.h += (c.p[1] - q.h) * (dt * 14.).min(1.);
                self.chase = Some(q);
                let y = q.y + oy;
                let dir = DVec3::new(
                    jsmath::sin(y) * jsmath::cos(op),
                    0.,
                    jsmath::cos(y) * jsmath::cos(op),
                );
                let blocked = world.wanted() > 0
                    && world.cars.iter().any(|o| {
                        let (x, z) = (o.p[0] - c.p[0], o.p[2] - c.p[2]);
                        let back = x * dir.x + z * dir.z;
                        let side = (x * dir.z - z * dir.x).abs();
                        o.id != c.id
                            && back > 1.5
                            && back < q.d + 4.
                            && side < 2.6
                            && (o.p[1] - c.p[1]).abs() < 3.
                    });
                self.over += (f64::from(u8::from(blocked)) - self.over) * (dt * 3.).min(1.);
                let mut a = DVec3::new(c.p[0], q.h, c.p[2]) + dir * q.d;
                a.y += height + jsmath::sin(op) * q.d + self.over * 2.3;
                self.ground.i = c.loc.i;
                let gh = world.terrain.ground(track, a.x, a.z, a.y, &mut self.ground) + 0.35;
                a.y = a.y.max(gh);
                camera.up = Vec3::new((r[1] * 0.12) as f32, 1., (r[7] * 0.12) as f32).normalize();
                camera.target = DVec3::new(
                    c.p[0] - dir.x * 3.2,
                    q.h + 0.55
                        + c.loc.sl * 2.6 * if input.look_back { -1. } else { 1. } * jsmath::cos(oy),
                    c.p[2] - dir.z * 3.2,
                );
                fov = 56.
                    + smooth(20., 100., sp) * 20.
                    + if c.boost { 2. } else { 0. }
                    + smooth(100., 260., sp) * 16.;
                let kerb = c.wh.iter().any(|w| w.surf == 1);
                let vb = sp * 0.00009 + if kerb { 0.004 } else { 0. } + self.shake * 0.05;
                a.x += jitter(vb);
                a.y += jitter(vb * 1.6);
                camera.position = a;
            } else if mode == TV {
                let n = track.n as f64;
                let stale = self.tv.as_ref().is_none_or(|tv| {
                    let gap = (tv.i as f64 - c.loc.i as f64 + n * 1.5) % n - n / 2.;
                    gap.abs() * track.ds > 170.
                });
                if stale {
                    let i = track.idx((c.loc.i as f64 + jsmath::round(120. / track.ds)) as i64);
                    let sg = if track.k[i] > 0. { -1. } else { 1. };
                    let b = f64::from(if sg > 0. { track.bl[i] } else { track.br[i] });
                    let q = track.at(i as f64, sg * (b - 1.));
                    self.tv = Some(TvPost {
                        i,
                        p: DVec3::new(q.x, q.y + 5.2, q.z),
                    });
                    self.cut = true;
                }
                camera.position = self.tv.as_ref().map_or(DVec3::ZERO, |t| t.p);
                let look = car_point(c, 0., 0.5, 0.);
                let at = match self.tv_look {
                    Some(l) if l.distance(look) < 40. => l.lerp(look, (dt * 11.).min(1.)),
                    _ => look,
                };
                self.tv_look = Some(at);
                camera.target = at;
                let td = camera.position.distance(look);
                fov = (1500. / td.max(20.)).clamp(9., 52.);
                dof = Some([(0.0024 * (td / 60.).clamp(0.4, 1.6)) as f32, td as f32]);
            } else {
                let eye = input.eye;
                let trav = c.d.trav.is_some();
                let at = match mode {
                    2 if f1 => [0., 1.13, 0.12],
                    2 => {
                        let h = match c.kind.key() {
                            "hook" => 2.62,
                            "suv" => 2.1,
                            "volt" => 1.78,
                            "van" => 2.16,
                            "bus" => 3.3,
                            "truck" => 2.75,
                            k if trav => eye[1] + if k == "dune" { 0.52 } else { 0.36 },
                            _ => 1.5,
                        };
                        [0., h, 0.2]
                    }
                    COCKPIT => eye,
                    _ if f1 => [0., 0.5, -2.45],
                    _ => [0., if trav { eye[1] * 0.62 } else { 0.62 }, -c.d.hl + 0.15],
                };
                self.gx += (c.g_lat.clamp(-5., 5.) - self.gx) * (dt * 7.).min(1.);
                self.gz += (c.g_lon.clamp(-6., 3.) - self.gz) * (dt * 7.).min(1.);
                let k3 = if mode == COCKPIT { 1. } else { 0.25 };
                let bounce = jitter(sp * 0.00003 + self.shake * 0.02);
                let a = car_point(
                    c,
                    at[0] - self.gx * 0.006 * k3,
                    at[1] + bounce - self.gx.abs() * 0.001 * k3,
                    at[2] - self.gz * 0.008 * k3,
                );
                camera.position = a;
                camera.up = Vec3::new(r[1] as f32, r[4] as f32, r[7] as f32);
                let steer = if mode == COCKPIT {
                    -c.steer * c.spec.lock * 0.0045
                } else {
                    0.
                };
                let y = oy + steer;
                let p = -op - if f1 && mode == 2 { 0.1 } else { 0.035 };
                let l = DVec3::new(
                    -jsmath::sin(y) * jsmath::cos(p),
                    jsmath::sin(p),
                    -jsmath::cos(y) * jsmath::cos(p),
                );
                camera.target = a + DVec3::new(
                    r[0] * l.x + r[1] * l.y + r[2] * l.z,
                    r[3] * l.x + r[4] * l.y + r[5] * l.z,
                    r[6] * l.x + r[7] * l.y + r[8] * l.z,
                );
                fov = if mode == COCKPIT { 70. } else { 66. } + smooth(30., 100., sp) * 10.;
            }
        }
        if let Some(c) = car.filter(|c| c.nitro > 0.) {
            fov += 11. * (c.nitro / 0.4).min(1.);
        }
        // Indoors the camera stays between the walls.
        if let Some(city) = &track.city {
            let lift = on_foot && world.lift.is_some_and(|l| l.who == input.player);
            let (at, eye) = (camera.target.to_array(), camera.position.to_array());
            if let Some(p) = city.indoors(at, eye, lift) {
                camera.position = DVec3::from_array(p);
            }
        }
        camera.near = if self.mode == COCKPIT && player.mode == PlayerMode::Drive {
            0.05
        } else {
            0.12
        };
        self.fov += (fov - self.fov) * if self.cut { 1. } else { (dt * 5.).min(1.) };
        camera.fov = self.fov as f32;
        // from the tower the sea reaches the horizon
        if track.roam && camera.position.y > 60. {
            camera.far = 130_000.;
        }
        // no motion blur from the speed of the lift
        let ride = world.lift.is_some_and(|l| l.who == input.player);
        let cut = std::mem::take(&mut self.cut) || ride;
        View {
            camera,
            dof,
            cut,
            ..Default::default()
        }
    }
}

/// Which of the menu's three shots is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuShot {
    /// A slow look around the standing car.
    #[default]
    Car,
    /// The player beside the car, close up.
    Driver,
    /// A flight along the circuit.
    Track,
}

/// What [`MenuRig::update`] looks at.
pub struct MenuScene<'a> {
    pub car: &'a Car,
    pub track: &'a Track,
    /// The figure beside the car.
    pub driver: &'a Ped,
    /// The window in logical pixels.
    pub size: [f64; 2],
}

/// The menu background (`menuFrame`).
#[derive(Default)]
pub struct MenuRig {
    time: f64,
    shot: MenuShot,
    eye: Option<(DVec3, DVec3)>,
    /// The flying eye and the point it follows.
    fly: Option<(DVec3, DVec3)>,
}

impl MenuRig {
    pub fn reset(&mut self) {
        self.eye = None;
        self.fly = None;
    }

    pub fn update(&mut self, shot: MenuShot, s: &MenuScene, orbit: &Orbit, dt: f64) -> View {
        self.time += dt;
        let [width, height] = s.size;
        let (narrow, portrait) = (width <= 820., width < height);
        let k = (self.time * 0.13).sin();
        let car = s.car;
        let (a, b, fov, dof) = match shot {
            MenuShot::Driver => {
                let p = DVec3::from_array(s.driver.p);
                let y = s.driver.yaw + orbit.yaw;
                let turn = y + 0.18 + k * 0.1;
                let dir = DVec3::new(-turn.sin(), 0., -turn.cos());
                let side = DVec3::new(dir.z, 0., -dir.x);
                let head = p.y + 1.58;
                let mut a = p + dir * (if portrait { 1.7 } else { 1.25 } + 0.5);
                a.y = head + 0.02 + orbit.pitch * 0.5;
                let mut b = DVec3::new(p.x, head - 0.1, p.z);
                if !narrow {
                    a -= side * 0.2;
                    b -= side * 0.2;
                }
                let dof = [0.016, if portrait { 2.1 } else { 1.65 }];
                (a, b, 30., Some(dof))
            }
            MenuShot::Track => {
                let t = s.track;
                let along = (self.time * 26.) % (t.n as f64 * t.ds);
                let i = t.idx((along / t.ds).round() as i64);
                let here = t.at(i as f64, 0.);
                let ahead = t.at(t.idx(i as i64 + (70. / t.ds).round() as i64) as f64, 0.);
                let want = DVec3::new(here.x, here.y + 14., here.z);
                let look = DVec3::new(ahead.x, ahead.y + 1., ahead.z);
                let (from, to) = self.fly.unwrap_or((want + DVec3::new(0., 2., 0.), look));
                let from = from.lerp(want, (dt * 1.4).min(1.));
                let to = to.lerp(look, (dt * 1.6).min(1.));
                self.fly = Some((from, to));
                (from, to, 56., None)
            }
            MenuShot::Car => {
                let r = &car.r;
                let at = |x: f64, y: f64, z: f64| {
                    DVec3::new(
                        car.p[0] + r[0] * x + r[1] * y + r[2] * z,
                        car.p[1] + r[3] * x + r[4] * y + r[5] * z,
                        car.p[2] + r[6] * x + r[7] * y + r[8] * z,
                    )
                };
                let an = 2.5 + k * 0.5 + orbit.yaw;
                let dist = if car.kind == VehicleId::F1 { 7.6 } else { 6.9 };
                // the original's distance leaves a long vehicle overflowing the view
                let dist = dist * if car.kind.def().hl > 2.7 { 1.45 } else { 1. };
                let mut a = at(an.sin() * -dist, 1.25 + orbit.pitch * 2.2, an.cos() * dist);
                let mut b = at(0., if narrow { 0.28 } else { -0.12 }, 0.);
                if narrow {
                    b.y -= 0.9;
                } else {
                    let f = (b - a).normalize_or_zero();
                    let right = DVec3::new(-f.z, 0., f.x);
                    a -= right * 1.25;
                    b -= right * 1.25;
                }
                let eye = self.eye.map_or(a, |e| e.0);
                let focus = eye.distance(DVec3::from_array(car.p)) - 1.4;
                let dof = [0.0085, focus.max(2.) as f32];
                (a, b, if narrow { 46. } else { 36. }, Some(dof))
            }
        };
        let cut = self.eye.is_none() || self.shot != shot;
        self.shot = shot;
        let (p, l) = match self.eye {
            Some((p, l)) if !cut => {
                let q = (dt * 5.).min(1.);
                (p.lerp(a, q), l.lerp(b, q))
            }
            _ => (a, b),
        };
        self.eye = Some((p, l));
        if cut && shot == MenuShot::Track {
            self.fly = None;
        }
        View {
            camera: Camera {
                position: p,
                target: l,
                fov,
                ..Default::default()
            },
            dof,
            cut,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup;

    #[test]
    fn every_camera_looks_at_its_car() {
        let raw = f1_core::track_data::all_raw();
        let meta = f1_core::circuits::circuit("monza").expect("monza");
        let raw = raw.iter().find(|r| r.id == "monza").expect("monza");
        let track = std::sync::Arc::new(f1_core::track::Track::new(raw, meta));
        let terrain = std::sync::Arc::new(f1_core::terrain::Terrain::new(&track));
        let settings = f1_ui::settings::Settings::default();
        let world = setup::world(&setup::Circuit { track, terrain }, &settings, false, 1);
        let car = world.car(world.players[0].me).expect("player car");
        let at = DVec3::from_array(car.p);
        let forward = DVec3::new(-car.r[2], -car.r[5], -car.r[8]);
        let mut rig = Rig::default();
        for mode in 0..MODES {
            let view = rig.update(
                &world,
                Input {
                    dt: 1. / 60.,
                    player: 0,
                    look_back: false,
                    dragging: false,
                    eye: [0., 0.9, 0.3],
                    random: &mut || 0.,
                },
            );
            let c = view.camera;
            let look = (c.target - c.position).normalize();
            assert!(c.fov > 5. && c.fov < 110., "mode {mode}: fov {}", c.fov);
            assert!(c.position.distance(at) < 250., "mode {mode}");
            if mode < TV {
                assert!(look.dot(forward) > 0.8, "mode {mode}: looks {look:?}");
            } else {
                assert!(look.dot((at - c.position).normalize()) > 0.99);
            }
            // Ahead of the CG only for the bumper and on board cameras.
            let along = (c.position - at).dot(forward);
            assert!(
                mode > 1 || mode == TV || along < -3.,
                "mode {mode}: {along}"
            );
            rig.next(false);
        }
    }
}
