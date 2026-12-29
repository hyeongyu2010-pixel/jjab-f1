//! Off-road weather on screen: `World::weather()` as the renderer's
//! atmosphere, weather variants of the surface shaders, rain and snow around
//! the cameras, and head lamp cones. Nothing here exists in clear weather.

use crate::world::Draw;
use f1_core::physics::Car;
use f1_core::vehicles::VehicleId;
use f1_core::weather::{WeatherState, BINS};
use f1_core::world::World;
use f1_render::glam::{DMat4, DVec3, Vec3};
use f1_render::{
    Atmosphere, Blend, DrawItem, Instance, Material, MaterialId, MeshData, MeshId, Renderer,
    ShaderId, Vertex, MAP_WIDTH, PROBE_VIEW,
};
use f1_scenery::Shader;

const COMMON: &str = include_str!("shaders/weather_common.wgsl");
const ROAD: &str = include_str!("shaders/weather_road.wgsl");
const TERRAIN: &str = include_str!("shaders/weather_terrain.wgsl");
const OBJECT: &str = include_str!("shaders/weather_object.wgsl");
const PRECIP: &str = include_str!("shaders/precip.wgsl");
const BEAM: &str = include_str!("shaders/beam.wgsl");
const SPRAY: &str = include_str!("shaders/spray.wgsl");
const GLOW: &str = include_str!("shaders/glow.wgsl");
/// Lamp halos show this far from a camera, metres.
const GLOW_FAR: f64 = 260.0;
/// Clumps in one car's rooster tails at particle quality 1.
const SPRAY_QUADS: f32 = 360.0;
/// Head lamp and spray draws stop this far from every camera.
const NEAR: f64 = 90.0;

/// Side of the box of drops around a camera, metres.
const BOX: f32 = 36.0;
/// Quads at full intensity and particle quality 1.
const DROPS: f32 = 9000.0;
/// Seconds between uploads of the ground map.
const MAP_EVERY: f64 = 0.25;
/// Head lamp cones show below this sight distance.
const BEAM_SIGHT: f64 = 700.0;

fn variant(base: &str, extra: &str, cover: f32) -> String {
    let mut s = base.replace("fn surface_hook(", "fn base_hook(");
    if !s.contains("fn base_hook(") {
        s.push_str("\nfn base_hook(s: ptr<function, Surface>, i: VsOut) {}\n");
    }
    s.push_str(&format!("\nconst WX_COVER: f32 = {cover:?};\n"));
    s.push_str(COMMON);
    s.push_str(extra);
    s
}

/// The weather variant of a shader's hooks, for
/// `Renderer::set_shader_decorator`; `None` keeps the shader.
pub fn decorate(hooks: &str) -> Option<String> {
    let scenery = |s| f1_scenery::shaders::source(s) == Some(hooks);
    if scenery(Shader::Road) {
        Some(variant(hooks, ROAD, 1.0))
    } else if scenery(Shader::Terrain) {
        Some(variant(hooks, TERRAIN, 1.0))
    } else if hooks == f1_gen::shaders::CAR {
        Some(variant(hooks, OBJECT, 0.55))
    } else if hooks.is_empty()
        || [
            Shader::Leaf,
            Shader::Rock,
            Shader::Cactus,
            Shader::Grass,
            Shader::Mountains,
        ]
        .into_iter()
        .any(scenery)
    {
        Some(variant(hooks, OBJECT, 1.0))
    } else {
        None
    }
}

struct Precip {
    shader: ShaderId,
    material: MaterialId,
    mesh: Option<(MeshId, u32)>,
}

struct Beams {
    mesh: MeshId,
    material: MaterialId,
}

struct Spray {
    mesh: MeshId,
    material: MaterialId,
}

struct Glows {
    mesh: MeshId,
    head: MaterialId,
    tail: MaterialId,
}

#[derive(Default)]
pub struct WeatherView {
    glows: Option<Glows>,
    spray: Option<Spray>,
    precip: Option<Precip>,
    beams: Option<Beams>,
    map: Vec<[u8; 4]>,
    map_age: f64,
    /// How far the drops have fallen and drifted, wrapped to the box.
    offset: Vec3,
    /// The first camera last frame, for the streaks.
    camera: Option<DVec3>,
    camera_velocity: Vec3,
    active: bool,
}

/// `n` quads with random seeds in the box; `uv` is the corner.
fn drops(n: u32) -> MeshData {
    let hash = |i: u32, k: u32| {
        let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B);
        x ^= x >> 16;
        x = x.wrapping_mul(0x7FEB_352D);
        x ^= x >> 15;
        (x >> 8) as f32 / (1 << 24) as f32
    };
    let mut mesh = MeshData::default();
    for i in 0..n {
        let position = [0, 1, 2].map(|k| (hash(i, k) - 0.5) * BOX);
        for uv in [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]] {
            mesh.vertices.push(Vertex {
                position,
                normal: [0., 1., 0.],
                uv,
                color: [1.; 4],
            });
        }
        let q = i * 4;
        mesh.indices
            .extend([q, q + 1, q + 2, q, q + 2, q + 3].iter());
    }
    mesh
}

/// An open cone from the lamp along -Z; `uv.y` runs out from the lamp.
fn cone() -> MeshData {
    const SIDES: u32 = 20;
    let (length, near, far) = (16.0f32, 0.09f32, 2.6f32);
    let mut mesh = MeshData::default();
    for i in 0..=SIDES {
        let a = i as f32 / SIDES as f32 * std::f32::consts::TAU;
        let (sin, cos) = a.sin_cos();
        for (t, radius) in [(0.0, near), (1.0, far)] {
            mesh.vertices.push(Vertex {
                position: [cos * radius, sin * radius * 0.6 - t * 0.5, -t * length],
                normal: [cos, sin, 0.],
                uv: [0., t],
                color: [1.; 4],
            });
        }
    }
    for i in 0..SIDES {
        let q = i * 2;
        mesh.indices
            .extend([q, q + 1, q + 2, q + 2, q + 1, q + 3].iter());
    }
    mesh
}

fn ground_map(state: &WeatherState, map: &mut Vec<[u8; 4]>) {
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    map.clear();
    for row in 0..state.rows() {
        for bin in 0..BINS.min(MAP_WIDTH as usize) {
            let g = state.ground(row, bin);
            map.push([byte(g.snow), byte(g.wet), byte(g.pack), byte(g.ice)]);
        }
    }
}

fn roofed(car: &Car) -> bool {
    !matches!(car.kind, VehicleId::F1 | VehicleId::Dune)
}

impl WeatherView {
    pub fn clear(&mut self, r: &mut Renderer) {
        if self.active {
            r.atmosphere = None;
            r.set_shader_decorator(None);
            self.active = false;
        }
        self.map.clear();
        self.camera = None;
    }

    pub(crate) fn draw(
        &mut self,
        r: &mut Renderer,
        world: &World,
        d: &Draw,
        root: impl Fn(usize) -> Option<DMat4>,
    ) {
        let Some(state) = world.weather() else {
            self.clear(r);
            return;
        };
        let sky = state.sky;
        self.map_age += d.dt;
        if !self.active || self.map_age >= MAP_EVERY || self.map.is_empty() {
            ground_map(state, &mut self.map);
            self.map_age = 0.0;
        }
        self.active = true;
        r.set_shader_decorator(Some(decorate));
        let atmosphere = r.atmosphere.get_or_insert_with(Atmosphere::default);
        atmosphere.snow = state.snow_depth() as f32;
        atmosphere.wet = state.wetness() as f32;
        atmosphere.overcast = sky.cloud.max(sky.fog) as f32;
        atmosphere.visibility = sky.visibility as f32;
        atmosphere.wind = sky.wind.map(|v| v as f32);
        // nothing lands on the eye of a driver under a roof
        let sheltered = d.eyes.first().is_some_and(|e| e.inside)
            && world
                .players
                .first()
                .and_then(|p| world.car(p.car?))
                .is_some_and(roofed);
        atmosphere.lens = match (sheltered, sky.rain > sky.snow) {
            (true, _) => 0.0,
            (false, true) => sky.rain as f32,
            (false, false) => -(sky.snow as f32),
        };
        atmosphere.map.clone_from(&self.map);

        self.precipitation(r, world, d);
        self.head_lamps(r, world, d, &root);
        self.spray(r, world, d, &root);
        self.lamp_halos(r, world, d, &root);
    }

    fn precipitation(&mut self, r: &mut Renderer, world: &World, d: &Draw) {
        let Some(state) = world.weather() else { return };
        let sky = state.sky;
        let rain = sky.rain > sky.snow;
        let amount = sky.rain.max(sky.snow) as f32;
        let dt = d.dt as f32;
        let Some(first) = d.eyes.first() else { return };
        // camera velocity, smoothed; a jump is not movement
        let position = first.camera.position;
        if let (Some(last), true) = (self.camera, dt > 0.0) {
            let moved = (position - last).as_vec3() / dt;
            if moved.length() < 130.0 {
                self.camera_velocity = self.camera_velocity.lerp(moved, (dt * 8.0).min(1.0));
            } else {
                self.camera_velocity = Vec3::ZERO;
            }
        }
        self.camera = Some(position);

        // the wind makes the storm: 0 in ordinary snow, 1 in a blizzard's gusts
        let storm = ((sky.wind[0].hypot(sky.wind[1]) as f32 - 7.0) / 7.0).clamp(0.0, 1.0);
        let many = DROPS * (1.0 + 1.3 * storm);
        let count = (amount * r.quality().particles * many / 500.0).round() as u32 * 500;
        if count == 0 {
            return;
        }
        let fall = if rain { -9.0 } else { -1.3 };
        let velocity = Vec3::new(sky.wind[0] as f32, fall, sky.wind[1] as f32);
        self.offset += velocity * dt;
        self.offset -= (self.offset / BOX).floor() * BOX;

        let precip = self.precip.get_or_insert_with(|| {
            let shader = r.add_shader(PRECIP);
            let material = r.add_material(Material {
                shader,
                blend: Blend::Premultiplied,
                unlit: true,
                fog: false,
                double_sided: true,
                cast_shadow: false,
                depth_write: Some(false),
                order: 20,
                ..Default::default()
            });
            Precip {
                shader,
                material,
                mesh: None,
            }
        });
        debug_assert!(precip.shader != ShaderId::STANDARD);
        let mesh = match precip.mesh {
            Some((mesh, n)) if n == count => mesh,
            Some((mesh, _)) => {
                r.update_mesh(mesh, drops(count));
                precip.mesh = Some((mesh, count));
                mesh
            }
            None => {
                let mesh = r.add_mesh(drops(count));
                precip.mesh = Some((mesh, count));
                mesh
            }
        };

        // the first player sitting under a roof keeps the drops out
        let roof = world.players.iter().enumerate().find_map(|(n, p)| {
            let eye = d.eyes.get(n).filter(|e| e.inside)?;
            let car = world.car(p.car?)?;
            roofed(car).then_some(eye.camera.position)
        });
        let relative = velocity - self.camera_velocity;
        if let Some(m) = r.material_mut(precip.material) {
            m.user[0] = [self.offset.x, self.offset.y, self.offset.z, BOX];
            m.user[1] = [
                relative.x,
                relative.y,
                relative.z,
                f32::from(u8::from(rain)),
            ];
            let at = roof.unwrap_or_default().as_vec3();
            m.user[2] = [at.x, at.y, at.z, if roof.is_some() { 2.4 } else { 0.0 }];
            let ground = world
                .players
                .first()
                .and_then(|p| world.car(p.car?))
                .map_or(position.y - 2.0, |c| c.p[1] - c.hcg());
            m.user[3] = [storm, ground as f32, 0.0, 0.0];
        }
        let material = precip.material;
        for (n, eye) in d.eyes.iter().enumerate() {
            r.draw_item(DrawItem {
                mesh,
                material,
                instance: Instance::from(DMat4::from_translation(eye.camera.position)),
                views: (1 << n) & !PROBE_VIEW,
            });
        }
    }

    fn head_lamps(
        &mut self,
        r: &mut Renderer,
        world: &World,
        d: &Draw,
        root: &impl Fn(usize) -> Option<DMat4>,
    ) {
        let Some(state) = world.weather() else { return };
        let sight = state.sky.visibility;
        if sight >= BEAM_SIGHT {
            return;
        }
        let beams = self.beams.get_or_insert_with(|| {
            let shader = r.add_shader(BEAM);
            Beams {
                mesh: r.add_mesh(cone()),
                material: r.add_material(Material {
                    shader,
                    blend: Blend::Additive,
                    unlit: true,
                    fog: false,
                    double_sided: true,
                    cast_shadow: false,
                    depth_write: Some(false),
                    order: 10,
                    ..Default::default()
                }),
            }
        });
        let strength = ((BEAM_SIGHT - sight) / BEAM_SIGHT) as f32;
        if let Some(m) = r.material_mut(beams.material) {
            m.user[0][0] = 1.1 * strength;
        }
        let (mesh, material) = (beams.mesh, beams.material);
        for car in &world.cars {
            let at = DVec3::from_array(car.p);
            if d.eyes.iter().all(|e| e.camera.position.distance(at) > NEAR) {
                continue;
            }
            let Some(root) = root(car.id) else { continue };
            for side in [-0.6, 0.6] {
                let lamp = DVec3::new(side, 0.62, -(car.d.hl - 0.05));
                r.draw_item(DrawItem {
                    mesh,
                    material,
                    instance: Instance::from(root * DMat4::from_translation(lamp)),
                    views: !PROBE_VIEW,
                });
            }
        }
    }

    /// Head and tail lamps shine out of thick snow and fog.
    fn lamp_halos(
        &mut self,
        r: &mut Renderer,
        world: &World,
        d: &Draw,
        root: &impl Fn(usize) -> Option<DMat4>,
    ) {
        let Some(state) = world.weather() else { return };
        let sight = state.sky.visibility;
        if sight >= BEAM_SIGHT {
            return;
        }
        let glows = self.glows.get_or_insert_with(|| {
            let shader = r.add_shader(GLOW);
            let halo = |r: &mut Renderer| {
                r.add_material(Material {
                    shader,
                    blend: Blend::Additive,
                    unlit: true,
                    fog: false,
                    double_sided: true,
                    cast_shadow: false,
                    depth_write: Some(false),
                    order: 18,
                    ..Default::default()
                })
            };
            Glows {
                mesh: r.add_mesh(drops(1)),
                head: halo(r),
                tail: halo(r),
            }
        });
        let k = ((BEAM_SIGHT - sight) / BEAM_SIGHT) as f32;
        for (material, colour, facing) in [
            (glows.head, [1.6, 1.45, 1.15], -1.0),
            (glows.tail, [1.8, 0.08, 0.04], 1.0),
        ] {
            if let Some(m) = r.material_mut(material) {
                m.user[0] = [colour[0] * k, colour[1] * k, colour[2] * k, facing];
            }
        }
        let (mesh, head, tail) = (glows.mesh, glows.head, glows.tail);
        for car in &world.cars {
            let at = DVec3::from_array(car.p);
            if d.eyes
                .iter()
                .all(|e| e.camera.position.distance(at) > GLOW_FAR)
            {
                continue;
            }
            let Some(root) = root(car.id) else { continue };
            for (material, z, y) in [(head, -(car.d.hl - 0.05), 0.62), (tail, car.d.hl, 0.7)] {
                for x in [-0.6, 0.6] {
                    let lamp = DVec3::new(x * car.d.hw, y, z);
                    r.draw_item(DrawItem {
                        mesh,
                        material,
                        instance: Instance::from(root * DMat4::from_translation(lamp)),
                        views: !PROBE_VIEW,
                    });
                }
            }
        }
    }

    /// Snow, or mud from a wet road, thrown back by the rear wheels.
    fn spray(
        &mut self,
        r: &mut Renderer,
        world: &World,
        d: &Draw,
        root: &impl Fn(usize) -> Option<DMat4>,
    ) {
        let Some(state) = world.weather() else { return };
        let snow = state.snow_depth() > 0.0;
        if !snow && state.wetness() < 0.4 {
            return;
        }
        let quads = (SPRAY_QUADS * r.quality().particles) as u32;
        if quads == 0 {
            return;
        }
        let spray = self.spray.get_or_insert_with(|| {
            let shader = r.add_shader(SPRAY);
            Spray {
                mesh: r.add_mesh(clumps(quads)),
                material: r.add_material(Material {
                    shader,
                    blend: Blend::Premultiplied,
                    unlit: true,
                    fog: false,
                    double_sided: true,
                    cast_shadow: false,
                    depth_write: Some(false),
                    order: 15,
                    ..Default::default()
                }),
            }
        });
        if let Some(m) = r.material_mut(spray.material) {
            let colour = if snow {
                [0.86, 0.9, 0.97]
            } else {
                [0.16, 0.11, 0.07]
            };
            m.user[0] = [colour[0], colour[1], colour[2], 0.0];
        }
        let (mesh, material) = (spray.mesh, spray.material);
        for car in &world.cars {
            let at = DVec3::from_array(car.p);
            let strength = ((car.speed.abs() - 4.0) / 26.0).min(1.0);
            if strength <= 0.0
                || car.air != 0
                || d.eyes.iter().all(|e| e.camera.position.distance(at) > NEAR)
            {
                continue;
            }
            let Some(root) = root(car.id) else { continue };
            let behind = DMat4::from_translation(DVec3::new(0.0, 0.0, car.d.hl * 0.75))
                * DMat4::from_scale(DVec3::splat(0.4 + 0.6 * strength));
            r.draw_item(DrawItem {
                mesh,
                material,
                instance: Instance::from(root * behind),
                views: !PROBE_VIEW,
            });
        }
    }
}

/// `n` quads; `position` is three seeds in 0..1 and `uv` the corner.
fn clumps(n: u32) -> MeshData {
    let mut mesh = drops(n);
    for v in &mut mesh.vertices {
        v.position = v.position.map(|x| x / BOX + 0.5);
    }
    mesh
}
