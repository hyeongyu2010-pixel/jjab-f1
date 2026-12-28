//! Feeds `f1_render::fx` (`fx.js`): smoke, dust, sparks, skid marks, from the cars of the world.

use f1_core::physics::Car;
use f1_core::vehicles::VehicleId;
use f1_core::world::World;
use f1_render::fx::{CarFx, Fx, WheelFx};
use f1_render::glam::{DVec3, Mat3, Vec3};
use f1_render::Renderer;

/// Cars farther from every camera than this leave nothing behind.
const NEAR: f64 = 260.;

pub struct Effects {
    fx: Fx,
    pub dirt: bool,
}

impl Effects {
    pub fn new(r: &mut Renderer, world: &World) -> Self {
        let dirt = world.track.dirt > 0.;
        Self {
            fx: Fx::new(r, dirt),
            dirt,
        }
    }

    /// A new race: no old marks.
    pub fn begin(&mut self) {
        self.fx.clear_skids();
    }

    /// One frame of simulated time. `eyes` are the camera positions.
    pub fn step(&mut self, world: &World, eyes: &[DVec3], dt: f32, quality: f32) {
        if dt <= 0. {
            return;
        }
        self.fx.dust = dust_colour(world);
        for car in &world.cars {
            let at = DVec3::from_array(car.p);
            if eyes.iter().all(|e| e.distance(at) >= NEAR) {
                continue;
            }
            self.fx.car(&state(world, car), dt, quality);
        }
        self.fx.update(dt);
    }

    /// Add this frame's marks and particles.
    pub fn draw(&mut self, r: &mut Renderer) {
        self.fx.draw(r);
    }
}

/// Wheels throw up snow or dark mud in place of dust.
fn dust_colour(world: &World) -> [f32; 3] {
    let dry = [0.6, 0.45, 0.3];
    match world.weather() {
        Some(w) if w.snow_depth() > 0. => [0.9, 0.93, 0.98],
        Some(w) => {
            let wet = w.wetness() as f32;
            let mud = [0.24, 0.17, 0.11];
            std::array::from_fn(|i| dry[i] + (mud[i] - dry[i]) * wet)
        }
        None => dry,
    }
}

fn vec3(v: [f64; 3]) -> Vec3 {
    Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32)
}

fn state(world: &World, c: &Car) -> CarFx {
    let entry = world.entry(c.id);
    let drift = entry.and_then(|e| e.ds.as_ref());
    let r = c.r.map(|v| v as f32);
    let axis = |i: usize| Vec3::new(r[i], r[i + 3], r[i + 6]);
    CarFx {
        id: c.id as u32,
        f1: c.kind == VehicleId::F1,
        speed: c.speed as f32,
        position: DVec3::from_array(c.p),
        velocity: vec3(c.v),
        rotation: Mat3::from_cols(axis(0), axis(1), axis(2)),
        wheel_radius: c.d.rw as f32,
        wheels: std::array::from_fn(|i| {
            let w = &c.wh[i];
            WheelFx {
                front: w.front,
                loaded: w.fz >= 50.,
                slip: w.slip as f32,
                surface: w.surf,
                contact: DVec3::new(w.cx, w.cy, w.cz),
                vx: w.vx as f32,
                vy: w.vy as f32,
                omega: w.om as f32,
                local_x: w.lx as f32,
                local_z: w.lz as f32,
            }
        }),
        drift_level: drift.map_or(0, |d| d.l as u8),
        drift: c.dz as f32,
        nitro: c.nitro as f32,
        nitro_level: c.nitro_l as u8,
        half_length: c.d.hl as f32,
        b: c.d.b as f32,
        cg_height: c.spec.hcg.unwrap_or(c.d.hcg) as f32,
        thrusters: c.d.push.is_some(),
        throttle: c.thr as f32,
        gear: c.gear as i8,
        air: c.air != 0,
        scrape: c.scrape as f32,
        ground: c.loc.h,
        hit: c.hit as f32,
        damage: c.damage as f32,
        cheat: entry.is_some_and(|e| e.is_cheat),
    }
}
