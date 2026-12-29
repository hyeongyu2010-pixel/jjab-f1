//! `fx.js`: smoke, dust, sparks, flames and clods, skid marks and the racing
//! line. Built on the public renderer API; the game feeds plain per car state.
use crate::{
    Blend, DMat4, DVec3, DrawItem, Instance, Material, MaterialId, MeshData, MeshId, Renderer,
    Vec3, Vertex,
};
use glam::Mat3;
use std::collections::HashMap;

pub const PARTICLE_HOOKS: &str = "
fn fx_hash(p: vec2f) -> f32 {
    var q = fract(vec3f(p.x, p.y, p.x) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}
fn fx_noise(p: vec2f) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(fx_hash(i), fx_hash(i + vec2f(1.0, 0.0)), f.x),
        mix(fx_hash(i + vec2f(0.0, 1.0)), fx_hash(i + vec2f(1.0, 1.0)), f.x), f.y);
}
// param: rotation or velocity x, velocity y, seed or velocity z, kind.
// The model is diag(cull radius, size, cull radius) at the particle.
fn vertex_hook(v: ptr<function, VertexData>, inst: InstanceData) {
    let corner = (*v).position.xy;
    let size = inst.model[1][1];
    let kind = inst.param.w;
    let center = inst.model[3].xyz;
    let p = (g.view * vec4f(center, 0.0)).xyz;
    var offset: vec3f;
    if kind > 0.5 && kind < 1.5 {
        // Sparks stretch along their motion on screen.
        let q = (g.view * vec4f(center - inst.param.xyz * 0.022, 0.0)).xyz;
        var d = q.xy - p.xy;
        let l = length(d) + 1e-4;
        d /= l;
        let n = vec2f(-d.y, d.x);
        offset = vec3f(d * (corner.x * 0.5 + 0.5) * l + n * corner.y * size, 0.0);
    } else {
        let c = cos(inst.param.x);
        let s = sin(inst.param.x);
        offset = vec3f(mat2x2f(c, s, -s, c) * corner * size, 0.0);
    }
    let world = (transpose(g.view) * vec4f(offset, 0.0)).xyz;
    (*v).position = world / vec3f(inst.model[0][0], inst.model[1][1], inst.model[2][2]);
    (*v).a = vec4f(corner, smoothstep(1.5, 7.0, -p.z), 0.0);
}
fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let u = i.a.xy;
    let near = i.a.z;
    let tint = i.color;
    let kind = i.param.w;
    let seed = i.param.z;
    let sun = vec3f(1.5, 1.45, 1.35);
    let r = length(u);
    let day = 1.0 - 0.93 * clamp(g.night.x * 2.0 - 1.0, 0.0, 1.0);
    var out: vec4f;
    if kind < 0.5 {
        if r > 1.0 { discard; }
        let q1 = fx_noise(u * 2.3 + seed);
        let q2 = fx_noise(u * 5.0 + seed);
        let a = (1.0 - smoothstep(0.1, 1.0, r + 0.6 * (q1 - 0.5) + 0.32 * (q2 - 0.5))) * tint.a * near;
        let n = normalize(vec3f(u + vec2f(q1 - 0.5, q2 - 0.5) * 0.9, sqrt(max(0.05, 1.0 - r * r))));
        let light = dot(n, (g.view * vec4f(g.sun.xyz, 0.0)).xyz) * 0.5 + 0.5;
        let c = tint.rgb * mix(vec3f(0.42, 0.50, 0.62), sun * 1.12, light * light);
        out = vec4f(c * day * a, a);
    } else if kind < 1.5 {
        out = vec4f(tint.rgb * ((1.0 - abs(u.y)) * tint.a), 0.0);
    } else if kind < 2.5 {
        out = vec4f(tint.rgb * (pow(max(0.0, 1.0 - r), 1.6) * tint.a), 0.0);
    } else {
        let a = (1.0 - smoothstep(0.55, 0.9, r + 0.5 * (fx_noise(u * 3.0 + seed) - 0.5))) * tint.a;
        out = vec4f(tint.rgb * (0.55 + 0.6 * (u.y * 0.5 + 0.5)) * sun * 0.7 * day * a, a);
    }
    (*s).base = out;
    (*s).emissive = vec3f(0.0);
}
";

/// user[0]: car speed, car distance, track length.
pub const LINE_HOOKS: &str = "
fn surface_hook(s: ptr<function, Surface>, i: VsOut) {
    let speed = m.user[0].x;
    let here = m.user[0].y;
    let total = m.user[0].z;
    let target_speed = i.color.r;
    let t = i.uv.x - here + total;
    let ahead = t - total * floor(t / total);
    if ahead < 4.0 || ahead > 210.0 { discard; }
    let need = (speed * speed - target_speed * target_speed) / (2.0 * max(ahead, 6.0));
    var c = mix(vec3f(0.05, 0.7, 0.22), vec3f(1.0, 0.72, 0.05), smoothstep(3.0, 20.0, need));
    c = mix(c, vec3f(1.0, 0.08, 0.03), smoothstep(24.0, 40.0, need));
    let chevron = step(0.32, fract(i.uv.x / 5.0));
    let alpha = chevron * 0.62 * smoothstep(4.0, 16.0, ahead) * (1.0 - smoothstep(120.0, 210.0, ahead))
        * (1.0 - smoothstep(0.75, 1.0, abs(i.uv.y)));
    (*s).base = vec4f(c * 1.6, alpha);
}
";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Smoke = 0,
    Spark = 1,
    Flame = 2,
    Clod = 3,
}

#[derive(Clone, Copy, Debug)]
pub struct Emit {
    pub kind: Kind,
    pub position: DVec3,
    pub velocity: Vec3,
    pub life: f32,
    pub size: f32,
    /// Size change per second.
    pub growth: f32,
    /// Linear radiance and opacity.
    pub color: [f32; 4],
}

#[derive(Clone, Copy)]
struct Particle {
    emit: Emit,
    left: f32,
    rotation: f32,
    seed: f32,
}

/// Contact state of one wheel.
#[derive(Clone, Copy, Debug, Default)]
pub struct WheelFx {
    pub front: bool,
    /// Vertical load of at least 50 N.
    pub loaded: bool,
    pub slip: f32,
    /// Surface index of the original's track.
    pub surface: u8,
    pub contact: DVec3,
    pub vx: f32,
    pub vy: f32,
    pub omega: f32,
    /// Wheel position in the car frame.
    pub local_x: f32,
    pub local_z: f32,
}

/// What the effects need to know about a car, with the original's names.
#[derive(Clone, Debug, Default)]
pub struct CarFx {
    pub id: u32,
    pub f1: bool,
    pub speed: f32,
    pub position: DVec3,
    pub velocity: Vec3,
    /// Columns are the car's local axes in the world (`c.R`).
    pub rotation: Mat3,
    pub wheel_radius: f32,
    pub wheels: [WheelFx; 4],
    /// Drift boost level (`c.ds.l`) and drift time (`c.dz`).
    pub drift_level: u8,
    pub drift: f32,
    pub nitro: f32,
    pub nitro_level: u8,
    /// `c.d.hl`, `c.d.B`, `c.spec.hcg || c.d.HCG`.
    pub half_length: f32,
    pub b: f32,
    pub cg_height: f32,
    /// Electric thrusters (`c.d.push`).
    pub thrusters: bool,
    pub throttle: f32,
    pub gear: i8,
    pub air: bool,
    pub scrape: f32,
    /// Ground height under the car.
    pub ground: f64,
    pub hit: f32,
    pub damage: f32,
    pub cheat: bool,
}

struct Skid {
    at: DVec3,
    left: DVec3,
    right: DVec3,
    alpha: f32,
}

const SKID_QUADS: usize = 5200;
const SKID_CHUNK: usize = 520;

struct SkidChunk {
    mesh: MeshId,
    data: MeshData,
    dirty: bool,
}

struct Line {
    mesh: MeshId,
    material: MaterialId,
    origin: DVec3,
    data: MeshData,
    length: f32,
}

pub struct Fx {
    particles: Vec<Particle>,
    next: usize,
    quad: MeshId,
    particle_material: MaterialId,
    skid_material: MaterialId,
    skids: Vec<SkidChunk>,
    skid_origin: Option<DVec3>,
    skid_next: usize,
    last: HashMap<u32, Skid>,
    hits: HashMap<u32, i32>,
    line: Option<Line>,
    line_shader: crate::ShaderId,
    /// Dust color of the track.
    pub dust: [f32; 3],
    random: u32,
}

fn quad_indices(mesh: &mut MeshData, quads: usize) {
    for i in 0..quads as u32 {
        let a = i * 4;
        mesh.indices.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
    }
}

fn empty_chunk() -> MeshData {
    let mut data = MeshData {
        vertices: vec![
            Vertex {
                color: [0.018, 0.018, 0.02, 0.],
                ..Default::default()
            };
            SKID_CHUNK * 4
        ],
        ..Default::default()
    };
    quad_indices(&mut data, SKID_CHUNK);
    data
}

impl Fx {
    /// `dirt` tracks get the larger particle pool.
    pub fn new(r: &mut Renderer, dirt: bool) -> Self {
        let mut quad = MeshData::default();
        for [x, y] in [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]] {
            quad.vertices.push(Vertex {
                position: [x, y, 0.],
                ..Default::default()
            });
        }
        quad.indices = vec![0, 1, 2, 0, 2, 3];
        let particle_shader = r.add_shader(PARTICLE_HOOKS);
        let line_shader = r.add_shader(LINE_HOOKS);
        let effect = Material {
            unlit: true,
            fog: false,
            cast_shadow: false,
            receive_shadow: false,
            double_sided: true,
            ..Default::default()
        };
        let particle_material = r.add_material(Material {
            shader: particle_shader,
            blend: Blend::Premultiplied,
            order: 950,
            ..effect.clone()
        });
        let skid_material = r.add_material(Material {
            blend: Blend::Alpha,
            depth_bias: 4,
            order: 5,
            ..effect
        });
        let skids = (0..SKID_QUADS / SKID_CHUNK)
            .map(|_| SkidChunk {
                mesh: r.add_mesh(empty_chunk()),
                data: empty_chunk(),
                dirty: false,
            })
            .collect();
        Self {
            particles: vec![
                Particle {
                    emit: Emit {
                        kind: Kind::Smoke,
                        position: DVec3::ZERO,
                        velocity: Vec3::ZERO,
                        life: 1.,
                        size: 0.,
                        growth: 0.,
                        color: [0.; 4],
                    },
                    left: 0.,
                    rotation: 0.,
                    seed: 0.,
                };
                if dirt { 1700 } else { 900 }
            ],
            next: 0,
            quad: r.add_mesh(quad),
            particle_material,
            skid_material,
            skids,
            skid_origin: None,
            skid_next: 0,
            last: HashMap::new(),
            hits: HashMap::new(),
            line: None,
            line_shader,
            dust: [0.6, 0.45, 0.3],
            random: 0x2545_f491,
        }
    }

    fn random(&mut self) -> f32 {
        let mut x = self.random;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.random = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Uniform in -0.5..0.5 times `scale`.
    fn jitter(&mut self, scale: f32) -> f32 {
        (self.random() - 0.5) * scale
    }

    pub fn emit(&mut self, emit: Emit) {
        let rotation = self.random() * std::f32::consts::TAU;
        let seed = self.random() * 40.;
        self.particles[self.next] = Particle {
            emit,
            left: emit.life,
            rotation,
            seed,
        };
        self.next = (self.next + 1) % self.particles.len();
    }

    pub fn alive(&self) -> usize {
        self.particles.iter().filter(|p| p.left > 0.).count()
    }

    pub fn clear_skids(&mut self) {
        for chunk in &mut self.skids {
            chunk.data = empty_chunk();
            chunk.dirty = true;
        }
        self.skid_origin = None;
        self.skid_next = 0;
        self.last.clear();
    }

    /// Extend the skid mark of wheel `id`. Alpha below 0.03 ends the mark.
    pub fn skid(&mut self, id: u32, at: DVec3, normal: Vec3, half_width: f32, alpha: f32) {
        if alpha < 0.03 {
            self.last.remove(&id);
            return;
        }
        let side = DVec3::new(f64::from(normal.x), 0., f64::from(normal.z)) * f64::from(half_width);
        let lift = DVec3::Y * 0.008;
        let (left, right) = (at - side + lift, at + side + lift);
        if let Some(last) = self.last.get(&id) {
            let d = (last.at.x - at.x).hypot(last.at.z - at.z);
            if d < 0.22 {
                return;
            }
            if d < 4. {
                let origin = *self.skid_origin.get_or_insert(at);
                let chunk = &mut self.skids[self.skid_next / SKID_CHUNK];
                let v = &mut chunk.data.vertices[self.skid_next % SKID_CHUNK * 4..][..4];
                let corners = [
                    (last.left, last.alpha),
                    (last.right, last.alpha),
                    (left, alpha),
                    (right, alpha),
                ];
                for (v, (p, a)) in v.iter_mut().zip(corners) {
                    v.position = (p - origin).as_vec3().into();
                    v.color[3] = a;
                }
                chunk.dirty = true;
                self.skid_next = (self.skid_next + 1) % SKID_QUADS;
            }
        }
        self.last.insert(
            id,
            Skid {
                at,
                left,
                right,
                alpha,
            },
        );
    }

    /// Dirt plumes, clods and mud spray behind a wheel.
    fn dirt(&mut self, c: &CarFx, w: &WheelFx, dt: f32, quality: f32, slide: f32) {
        let k_color = self.dust;
        let mud = w.surface == 6;
        let big = if c.wheel_radius > 0.6 { 1.7 } else { 1. };
        let k = (c.speed / 32.).min(1.);
        let rate = if mud {
            16.
        } else if w.surface == 7 {
            62.
        } else {
            44.
        } * k
            * (1. + slide.min(1.6) * 0.9)
            * quality.max(0.45)
            * if w.front { 0.45 } else { 1. };
        let v = c.velocity;
        let mut q = dt * rate;
        while q > 0. {
            if self.random() < q {
                let t = f64::from(self.random() * dt);
                let a = (if mud { 0.12 } else { 0.17 } + 0.07 * self.random())
                    * if w.front { 0.55 } else { 1. };
                let offset = DVec3::new(
                    -f64::from(v.x) * t + f64::from(self.jitter(0.4)),
                    0.12,
                    -f64::from(v.z) * t + f64::from(self.jitter(0.4)),
                );
                let velocity = Vec3::new(
                    v.x * 0.24 + self.jitter(2.6),
                    0.8 + self.random() * 1.9,
                    v.z * 0.24 + self.jitter(2.6),
                );
                let life = if mud { 0.6 } else { 1.1 } + self.random() * 1.2;
                let growth = if mud { 1.6 } else { 3. } * (0.7 + 0.6 * self.random()) * big;
                self.emit(Emit {
                    kind: Kind::Smoke,
                    position: w.contact + offset,
                    velocity,
                    life,
                    size: 0.34 * big,
                    growth,
                    color: [k_color[0], k_color[1], k_color[2], a * (0.55 + 0.45 * k)],
                });
            }
            q -= 1.;
        }
        if self.random() < dt * if mud { 85. } else { 26. } * k * (1. + slide) {
            for _ in 0..if mud { 2 } else { 1 } {
                let s = if mud {
                    0.035 + self.random() * 0.06
                } else {
                    0.018 + self.random() * 0.03
                };
                let d = if mud { 0.2 } else { 0.5 };
                let offset = DVec3::new(
                    f64::from(self.jitter(0.25)),
                    0.1,
                    f64::from(self.jitter(0.25)),
                );
                let velocity = Vec3::new(
                    v.x * (0.35 + 0.3 * self.random()) + self.jitter(5.),
                    2.2 + self.random() * if mud { 6. } else { 4.2 },
                    v.z * (0.35 + 0.3 * self.random()) + self.jitter(5.),
                );
                let life = 0.55 + self.random() * 0.6;
                self.emit(Emit {
                    kind: Kind::Clod,
                    position: w.contact + offset,
                    velocity,
                    life,
                    size: s * big,
                    growth: 0.,
                    color: [k_color[0] * d, k_color[1] * d, k_color[2] * d, 0.95],
                });
            }
        }
    }

    /// `Fx.car`: everything one car leaves behind in this step.
    pub fn car(&mut self, c: &CarFx, dt: f32, quality: f32) {
        const BOOST: [[f32; 3]; 3] = [[3., 8., 20.], [18., 7., 1.4], [15., 3.5, 20.]];
        let v = c.velocity;
        let axis = [c.rotation.x_axis, c.rotation.y_axis, c.rotation.z_axis];
        let speed = c.speed;
        for (i, w) in c.wheels.iter().enumerate() {
            let id = c.id * 4 + i as u32;
            if !w.loaded {
                self.skid(id, w.contact, Vec3::X, 0., 0.);
                continue;
            }
            let slide = (w.slip - 1.12).max(0.);
            let road = w.surface < 2 || w.surface == 4;
            let dirt = w.surface > 4;
            let wheel_speed = (w.vx - w.omega * c.wheel_radius).hypot(w.vy);
            let width = if c.f1 {
                if w.front {
                    0.12
                } else {
                    0.16
                }
            } else {
                0.1
            };
            let alpha = if road {
                (slide * 0.7 * (wheel_speed / 4.).min(1.)).min(0.62)
            } else if w.surface == 2 && speed > 4. {
                0.42
            } else if dirt && speed > 2. {
                (0.1 + slide * 0.12).min(0.3)
            } else {
                0.
            };
            self.skid(id, w.contact, axis[0], width, alpha);
            if dirt && speed > 4. {
                self.dirt(c, w, dt, quality, slide);
            }
            if road && !w.front && w.slip > 2.3 && speed > 5. {
                let mut q = dt * (60. + 50. * quality);
                while q > 0. {
                    if self.random() < q {
                        let t = f64::from(self.random() * dt);
                        let offset = DVec3::new(
                            -f64::from(v.x) * t + f64::from(self.jitter(0.35)),
                            0.2,
                            -f64::from(v.z) * t + f64::from(self.jitter(0.35)),
                        );
                        let velocity = Vec3::new(
                            v.x * 0.3 + self.jitter(2.2),
                            0.9 + self.random() * 1.3,
                            v.z * 0.3 + self.jitter(2.2),
                        );
                        let life = 1.5 + self.random() * 1.5;
                        self.smoke(
                            w.contact + offset,
                            velocity,
                            life,
                            0.55,
                            2.9,
                            [0.9, 0.91, 0.94, 0.62],
                        );
                    }
                    q -= 1.;
                }
            }
            if road && slide > 0.35 && wheel_speed > 5. && self.random() < dt * 55. * quality {
                let velocity = Vec3::new(
                    v.x * 0.16 + self.jitter(1.),
                    0.7 + self.random(),
                    v.z * 0.16 + self.jitter(1.),
                );
                let life = 0.9 + self.random() * 0.9;
                let a = (0.1 + slide * 0.16).min(0.42);
                self.smoke(
                    w.contact + DVec3::Y * 0.1,
                    velocity,
                    life,
                    0.28,
                    2.,
                    [0.86, 0.87, 0.9, a],
                );
            }
            if !road
                && !dirt
                && speed > 6.
                && self.random() < dt * 60. * quality * (speed / 25.).min(1.)
            {
                let color = if w.surface == 3 {
                    [0.56, 0.49, 0.38, 0.42]
                } else {
                    [0.34, 0.3, 0.17, 0.26]
                };
                let velocity = Vec3::new(
                    v.x * 0.3 + self.jitter(2.),
                    1. + self.random() * 2.,
                    v.z * 0.3 + self.jitter(2.),
                );
                let life = 0.8 + self.random() * 1.1;
                self.smoke(
                    w.contact + DVec3::Y * 0.08,
                    velocity,
                    life,
                    0.22,
                    2.6,
                    color,
                );
                if self.random() < 0.3 {
                    let velocity = Vec3::new(
                        v.x * 0.4 + self.jitter(5.),
                        2. + self.random() * 4.,
                        v.z * 0.4 + self.jitter(5.),
                    );
                    self.spark(
                        w.contact + DVec3::Y * 0.1,
                        velocity,
                        0.6,
                        0.015,
                        [0.12, 0.1, 0.05],
                    );
                }
            }
        }
        let back = (v * dt).as_dvec3();
        let at = |x: f32, y: f32, z: f32| {
            c.position - back + (c.rotation * Vec3::new(x, y, z)).as_dvec3()
        };
        if c.drift_level > 0 && c.drift > 0.2 {
            let color = BOOST[usize::from(c.drift_level - 1).min(2)];
            for w in c.wheels.iter().filter(|w| !w.front && w.loaded) {
                for _ in 0..2 + c.drift_level {
                    if self.random() < dt * 70. * quality.max(0.7) {
                        let offset = DVec3::new(
                            f64::from(self.jitter(0.3)),
                            0.04,
                            f64::from(self.jitter(0.3)),
                        );
                        let velocity = Vec3::new(
                            v.x * 0.55 + self.jitter(6.),
                            1.2 + self.random() * 4.5,
                            v.z * 0.55 + self.jitter(6.),
                        );
                        let life = 0.25 + self.random() * 0.4;
                        self.spark(w.contact + offset, velocity, life, 0.012, color);
                    }
                }
            }
        }
        if c.nitro > 0. {
            let level = c.nitro_level.clamp(1, 3);
            let color = BOOST[usize::from(level - 1)];
            let b = if c.f1 { 2.5 } else { c.half_length + 0.02 };
            let y = if c.f1 { 0.16 } else { -0.16 };
            let e = (c.nitro / 0.25).min(1.);
            for s in if c.f1 { [-0.12, 0.12] } else { [-0.34, 0.34] } {
                for q in 0..5 {
                    let t = b + q as f32 * 0.17 + self.random() * 0.17;
                    let velocity = v + axis[2] * 13. + Vec3::Y * self.jitter(1.);
                    let life = 0.06 + self.random() * 0.07;
                    let size = (0.24 - q as f32 * 0.028 + self.random() * 0.06)
                        * (0.8 + 0.15 * f32::from(level));
                    self.flame(
                        at(s, y, t),
                        velocity,
                        life,
                        size,
                        -0.7,
                        [color[0] * e, color[1] * e, color[2] * e, 0.8],
                    );
                }
            }
        }
        // Electric thrusters: three rear nozzles, and four downward in flight.
        if c.thrusters && (c.throttle > 0.15 && c.gear > 0 || c.air) {
            let t = if c.air {
                c.throttle.max(0.25)
            } else {
                c.throttle * (0.35 + speed / 60.).min(1.)
            };
            let h = c.cg_height;
            for (x, radius) in [(-0.43, 0.15), (0., 0.19), (0.43, 0.15)] {
                for q in 0..4 {
                    let z = c.half_length + 0.04 + q as f32 * 0.2 * t + self.random() * 0.14;
                    let life = 0.04 + self.random() * 0.06 * t;
                    self.flame(
                        at(x, 0.57 - h, z),
                        v + axis[2] * 15.,
                        life,
                        radius * (1.1 - q as f32 * 0.16) * (0.7 + 0.4 * t),
                        -0.8,
                        [1.2 * t, 9. * t, 13. * t, 0.75],
                    );
                }
            }
            if c.air {
                for w in &c.wheels {
                    for q in 0..3 {
                        let y = 0.06 - h - q as f32 * 0.16 - self.random() * 0.12;
                        let life = 0.04 + self.random() * 0.06;
                        self.flame(
                            at(w.local_x * 0.92, y, w.local_z),
                            v - axis[1] * 13.,
                            life,
                            0.17 - q as f32 * 0.035,
                            -0.7,
                            [1., 7.5, 11., 0.7],
                        );
                    }
                }
            }
        }
        if c.scrape > 0.2 {
            for k in 0.. {
                if k as f32 >= 3. * quality {
                    break;
                }
                if self.random() < c.scrape * dt * 90. {
                    let b = c.b - 0.1;
                    let mut p = c.position + (axis[2] * b).as_dvec3();
                    p.x += f64::from(self.jitter(0.5));
                    p.z += f64::from(self.jitter(0.5));
                    p.y = c.ground + 0.03;
                    let velocity = Vec3::new(
                        v.x * (0.45 + self.random() * 0.35) + self.jitter(4.),
                        1. + self.random() * 4.2,
                        v.z * (0.45 + self.random() * 0.35) + self.jitter(4.),
                    );
                    let life = 0.3 + self.random() * 0.5;
                    self.spark(p, velocity, life, 0.009, [14., 5.5, 1.2]);
                }
            }
        }
        if c.hit > 3. && self.hits.insert(c.id, c.hit.round() as i32) != Some(c.hit.round() as i32)
        {
            for k in 0.. {
                if k as f32 >= (c.hit * 2.2).min(26.) {
                    break;
                }
                let offset = DVec3::new(
                    f64::from(self.jitter(2.)),
                    f64::from(self.random() * 0.4),
                    f64::from(self.jitter(2.)),
                );
                let velocity = Vec3::new(
                    v.x * 0.5 + self.jitter(12.),
                    1. + self.random() * 6.,
                    v.z * 0.5 + self.jitter(12.),
                );
                let life = 0.4 + self.random() * 0.6;
                self.spark(c.position + offset, velocity, life, 0.011, [13., 5., 1.]);
            }
        }
        if c.damage > 0.75 && self.random() < dt * 14. {
            let p = c.position + (axis[2] * 1.2).as_dvec3() + DVec3::Y * 0.4;
            let velocity = Vec3::new(v.x * 0.4, 1.4, v.z * 0.4);
            self.smoke(p, velocity, 1.6, 0.25, 1.6, [0.2, 0.2, 0.21, 0.34]);
        }
        if c.cheat && c.throttle > 0.2 {
            for s in [-0.16, 0.16] {
                for k in 0..2 {
                    let b = 2.55 + k as f32 * 0.3;
                    let velocity = v + axis[2] * 16. + Vec3::Y * self.jitter(1.);
                    let life = 0.12 + self.random() * 0.1;
                    let size = 0.26 + self.random() * 0.12;
                    let t = c.throttle;
                    self.flame(
                        at(s, 0., b) + DVec3::Y * 0.16,
                        velocity,
                        life,
                        size,
                        -1.2,
                        [5. * t, 9. * t, 22. * t, 0.7],
                    );
                }
            }
        }
    }

    fn smoke(
        &mut self,
        position: DVec3,
        velocity: Vec3,
        life: f32,
        size: f32,
        growth: f32,
        color: [f32; 4],
    ) {
        self.emit(Emit {
            kind: Kind::Smoke,
            position,
            velocity,
            life,
            size,
            growth,
            color,
        });
    }

    fn spark(&mut self, position: DVec3, velocity: Vec3, life: f32, size: f32, rgb: [f32; 3]) {
        self.emit(Emit {
            kind: Kind::Spark,
            position,
            velocity,
            life,
            size,
            growth: 0.,
            color: [rgb[0], rgb[1], rgb[2], 1.],
        });
    }

    fn flame(
        &mut self,
        position: DVec3,
        velocity: Vec3,
        life: f32,
        size: f32,
        growth: f32,
        color: [f32; 4],
    ) {
        self.emit(Emit {
            kind: Kind::Flame,
            position,
            velocity,
            life,
            size,
            growth,
            color,
        });
    }

    /// The racing line ribbon. `points` are `(left, right, distance)` along a
    /// closed or open line.
    pub fn set_line(&mut self, r: &mut Renderer, points: &[(DVec3, DVec3, f32)], length: f32) {
        if let Some(old) = self.line.take() {
            r.remove_mesh(old.mesh);
            r.remove_material(old.material);
        }
        let Some(&(origin, _, _)) = points.first() else {
            return;
        };
        let mut data = MeshData::default();
        for &(left, right, distance) in points {
            for (p, side) in [(left, -1.), (right, 1.)] {
                data.vertices.push(Vertex {
                    position: (p + DVec3::Y * 0.015 - origin).as_vec3().into(),
                    uv: [distance, side],
                    color: [0., 0., 0., 1.],
                    ..Default::default()
                });
            }
        }
        for i in 0..points.len().saturating_sub(1) as u32 {
            let a = i * 2;
            data.indices.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
        let mesh = r.add_mesh(data.clone());
        let material = r.add_material(Material {
            shader: self.line_shader,
            blend: Blend::Alpha,
            depth_bias: 6,
            order: 6,
            unlit: true,
            fog: false,
            cast_shadow: false,
            receive_shadow: false,
            double_sided: true,
            ..Default::default()
        });
        self.line = Some(Line {
            mesh,
            material,
            origin,
            data,
            length,
        });
    }

    /// Target speed at each point given to `set_line`.
    pub fn set_profile(&mut self, r: &mut Renderer, speeds: &[f32]) {
        let Some(line) = &mut self.line else { return };
        for (pair, &speed) in line.data.vertices.chunks_mut(2).zip(speeds.iter().cycle()) {
            pair.iter_mut().for_each(|v| v.color[0] = speed);
        }
        r.update_mesh(line.mesh, line.data.clone());
    }

    /// Show the line for a car at `distance` going `speed`.
    pub fn draw_line(&mut self, r: &mut Renderer, speed: f32, distance: f32, views: u8) {
        let Some(line) = &self.line else { return };
        if let Some(m) = r.material_mut(line.material) {
            m.user[0] = [speed, distance, line.length, 0.];
        }
        r.draw_item(DrawItem {
            mesh: line.mesh,
            material: line.material,
            instance: DMat4::from_translation(line.origin).into(),
            views,
        });
    }

    /// Advance the particles by `dt`.
    pub fn update(&mut self, dt: f32) {
        for p in self.particles.iter_mut().filter(|p| p.left > 0.) {
            p.left -= dt;
            let e = &mut p.emit;
            match e.kind {
                Kind::Spark | Kind::Clod => e.velocity.y -= 9.8 * dt,
                Kind::Smoke => e.velocity *= (-dt * 1.6).exp(),
                Kind::Flame => {}
            }
            e.position += (e.velocity * dt).as_dvec3();
            e.size = (e.size + e.growth * dt).max(0.001);
        }
    }

    /// Add skid marks and particles to this frame's draw list.
    pub fn draw(&mut self, r: &mut Renderer) {
        if let Some(origin) = self.skid_origin {
            for chunk in &mut self.skids {
                if std::mem::take(&mut chunk.dirty) {
                    r.update_mesh(chunk.mesh, chunk.data.clone());
                }
                r.draw(
                    chunk.mesh,
                    self.skid_material,
                    DMat4::from_translation(origin),
                );
            }
        }
        for p in self.particles.iter().filter(|p| p.left > 0.) {
            let e = &p.emit;
            let t = (p.left / e.life).max(0.);
            let alpha = e.color[3]
                * if e.kind == Kind::Smoke {
                    ((1. - t) * 8.).min(1.) * t
                } else {
                    t
                };
            let spark = e.kind == Kind::Spark;
            let reach = if spark {
                e.size + e.velocity.length() * 0.022
            } else {
                e.size
            };
            let scale = DVec3::new(f64::from(reach), f64::from(e.size), f64::from(reach));
            let param = if spark {
                [
                    e.velocity.x,
                    e.velocity.y,
                    e.velocity.z,
                    e.kind as u8 as f32,
                ]
            } else {
                [
                    p.rotation + (1. - t) * 0.8,
                    e.velocity.y,
                    p.seed,
                    e.kind as u8 as f32,
                ]
            };
            r.draw_item(DrawItem {
                mesh: self.quad,
                material: self.particle_material,
                instance: Instance {
                    transform: DMat4::from_scale_rotation_translation(
                        scale,
                        glam::DQuat::IDENTITY,
                        e.position,
                    ),
                    color: [e.color[0], e.color[1], e.color[2], alpha],
                    param,
                },
                views: !crate::PROBE_VIEW,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skids_need_distance_and_particles_expire() {
        let mut r = Renderer::default();
        let mut fx = Fx::new(&mut r, false);
        for i in 0..4 {
            fx.skid(1, DVec3::new(f64::from(i) * 0.5, 0., 0.), Vec3::Z, 0.1, 0.5);
        }
        assert_eq!(fx.skid_next, 3);
        fx.smoke(DVec3::ZERO, Vec3::ZERO, 0.5, 1., 0., [1.; 4]);
        assert_eq!(fx.alive(), 1);
        fx.update(0.6);
        assert_eq!(fx.alive(), 0);
    }
}
