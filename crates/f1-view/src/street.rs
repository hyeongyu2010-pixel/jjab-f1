//! What stands and drives in the city besides the cars of the race: cars
//! parked at the kerb and the lamps on taxi roofs.

use std::collections::HashMap;

use f1_core::city::kerb::CIVIL;
use f1_core::physics::{Car, DriverKind};
use f1_core::vehicles::{SpecPatch, TyreId, VehicleId};
use f1_core::world::{Badge, World};
use f1_gen::paint::{Canvas, TextAlign, TextBaseline};
use f1_render::glam::{DMat4, DVec3, DVec4};
use f1_render::{Blend, Material, MaterialId, MeshData, MeshId, Renderer, Vertex};

use crate::cars::{Garage, Still};
use crate::upload;

/// Parked cars further than this from every camera are not drawn.
const FAR: f64 = 260.0;

#[derive(Default)]
pub struct Street {
    looks: Vec<Still>,
    /// Where each parking place stands, by place number.
    roots: HashMap<usize, DMat4>,
    cab: Option<(MeshId, MaterialId)>,
    glass: Option<Glass>,
    beacon: Option<Beacon>,
    lift: Option<(MeshId, MaterialId)>,
}

struct Glass {
    pane: MeshId,
    clear: MaterialId,
    shard: MeshId,
    alarm: MaterialId,
    calm: MaterialId,
}

struct Beacon {
    sign: (MeshId, MaterialId),
    lamp: MeshId,
    /// Red, blue, and both dark.
    lit: [MaterialId; 4],
}

impl Street {
    /// The garage drops the shared paint between races.
    pub fn clear(&mut self) {
        self.looks.clear();
    }

    pub fn draw(&mut self, g: &mut Garage, r: &mut Renderer, world: &World, eyes: &[DVec3]) {
        let Some(parked) = &world.parked else { return };
        if self.looks.is_empty() {
            self.looks = CIVIL
                .iter()
                .map(|(kind, paint)| {
                    let car = Car::new(SpecPatch::EMPTY, TyreId::Medium, *kind);
                    Still::new(g, r, &car, paint.map(String::from))
                })
                .collect();
        }
        let near = |p: [f64; 3]| {
            let p = DVec3::from_array(p);
            eyes.iter().map(|e| e.distance(p)).fold(f64::MAX, f64::min)
        };
        let city = world.track.city.as_ref();
        for (k, slot) in parked.still() {
            let d = near(slot.p);
            if d > FAR {
                continue;
            }
            let root = *self.roots.entry(k).or_insert_with(|| {
                let up = city.map_or(DVec3::Y, |c| {
                    let g = c.ground(slot.p[0], slot.p[2], slot.p[1]);
                    DVec3::new(-g.dx, 1.0, -g.dz).normalize()
                });
                let back = DVec3::new(-slot.f[0], 0.0, -slot.f[1]);
                let right = up.cross(back).normalize();
                DMat4::from_cols(
                    right.extend(0.0),
                    up.extend(0.0),
                    right.cross(up).extend(0.0),
                    DVec4::new(slot.p[0], slot.p[1], slot.p[2], 1.0),
                )
            });
            g.draw_still(r, &self.looks[slot.look], root, d);
        }
        self.cabs(r, world, near);
        self.showroom(r, world, near);
        self.beacons(r, world, near);
        self.cabin(r, world);
    }

    /// The lift of the tower while somebody rides it.
    fn cabin(&mut self, r: &mut Renderer, world: &World) {
        use f1_core::city::tower::{CABIN, CABIN_HALF};
        let (Some(l), Some(v)) = (
            world.lift,
            world.track.city.as_ref().and_then(|c| c.tower()),
        ) else {
            return;
        };
        let (mesh, material) = *self.lift.get_or_insert_with(|| {
            let k = 2.0 * CABIN_HALF as f32;
            (
                r.add_mesh(room(k, 2.9)),
                r.add_material(Material {
                    emissive: [0.16, 0.155, 0.14],
                    roughness: 0.35,
                    double_sided: true,
                    cast_shadow: false,
                    ..Default::default()
                }),
            )
        });
        let [x, z] = v.world(0.0, CABIN);
        let at = DVec3::new(x, v.floor + l.height(), z);
        r.draw(
            mesh,
            material,
            DMat4::from_translation(at) * DMat4::from_rotation_y(-v.ang),
        );
    }

    /// The glass of the showroom, its splinters and the alarm lamps.
    fn showroom(&mut self, r: &mut Renderer, world: &World, near: impl Fn([f64; 3]) -> f64) {
        let (Some(h), Some(city)) = (&world.heist, &world.track.city) else {
            return;
        };
        let g = self.glass.get_or_insert_with(|| {
            let clear = Material {
                color: [0.08, 0.14, 0.16, 0.16],
                roughness: 0.04,
                blend: Blend::Alpha,
                double_sided: true,
                cast_shadow: false,
                ..Default::default()
            };
            let lamp = |c: [f32; 4]| Material {
                color: c,
                unlit: true,
                cast_shadow: false,
                ..Default::default()
            };
            Glass {
                pane: r.add_mesh(upload::sign_box([1.0, 1.0, 1.0])),
                shard: r.add_mesh(splinter()),
                clear: r.add_material(clear),
                alarm: r.add_material(lamp([3.0, 0.12, 0.08, 1.0])),
                calm: r.add_material(lamp([0.25, 0.02, 0.02, 1.0])),
            }
        });
        for (k, (pane, broken)) in city.panes.iter().zip(&h.broken).enumerate() {
            let a = DVec3::new(pane.a[0], pane.y0, pane.a[1]);
            let b = DVec3::new(pane.b[0], pane.y1, pane.b[1]);
            if near(((a + b) * 0.5).to_array()) > 320.0 {
                continue;
            }
            let along = DVec3::new(b.x - a.x, 0.0, b.z - a.z);
            let (l, high) = (along.length(), b.y - a.y);
            let x = along / l;
            let z = x.cross(DVec3::Y);
            let Some(hole) = broken else {
                let mid = (a + b) * 0.5;
                let m = DMat4::from_cols(
                    (x * (l - 0.1)).extend(0.0),
                    (DVec3::Y * high).extend(0.0),
                    (z * 0.03).extend(0.0),
                    mid.extend(1.0),
                );
                r.draw(g.pane, g.clear, m);
                continue;
            };
            // Splinters fly with the car and stay on the ground for a while.
            if hole.t > 40.0 {
                continue;
            }
            let v = DVec3::from_array(hole.v);
            let n = 90;
            for i in 0..n {
                let q = |j: usize| f1_core::track::hash((k * 1000 + i * 7 + j) as f64 * 1.37);
                let start = a + x * (l * q(0)) + DVec3::Y * (high * q(1));
                let speed =
                    v * (0.25 + 0.55 * q(2)) + x * (q(3) - 0.5) * 5.0 + DVec3::Y * (q(4) * 3.0);
                let floor = pane.y0 + 0.03;
                let up = speed.y;
                let land = (up + (up * up + 19.6 * (start.y - floor)).sqrt()) / 9.8;
                let t = hole.t.min(land);
                let slide = (hole.t - t).min(0.4);
                let p = start + speed * (t + slide * 0.3) - DVec3::Y * (4.9 * t * t);
                let p = DVec3::new(p.x, p.y.max(floor), p.z);
                let spin = if hole.t < land {
                    t * (4.0 + 9.0 * q(5))
                } else {
                    0.0
                };
                let size = 0.12 + 0.3 * q(6);
                let m = DMat4::from_translation(p)
                    * DMat4::from_rotation_y(q(7) * std::f64::consts::TAU)
                    * DMat4::from_rotation_x(spin)
                    * DMat4::from_scale(DVec3::splat(size));
                r.draw(g.shard, g.clear, m);
            }
        }
        let Some(v) = city.pads.first().map(|p| &city.venues[p.venue]) else {
            return;
        };
        let on = h.alarm > 0.0 && (h.alarm * 4.0) as i64 % 2 == 0;
        for x in [-0.8, 0.0, 0.8] {
            let q = v.world(x * v.half[0], v.half[1] + 0.42);
            let m = DMat4::from_translation(DVec3::new(q[0], v.floor + v.h + 0.95, q[1]))
                * DMat4::from_scale(DVec3::new(0.5, 0.3, 0.3));
            r.draw(g.pane, if on { g.alarm } else { g.calm }, m);
        }
    }

    /// The light bar of the police.
    fn beacons(&mut self, r: &mut Renderer, world: &World, near: impl Fn([f64; 3]) -> f64) {
        for (c, e) in world.cars.iter().zip(&world.entries) {
            if e.badge != Badge::Police || c.p[1] < -400.0 || near(c.p) > 420.0 {
                continue;
            }
            let b = self.beacon.get_or_insert_with(|| {
                let lamp = |c: [f32; 3]| Material {
                    color: [c[0], c[1], c[2], 1.0],
                    unlit: true,
                    cast_shadow: false,
                    ..Default::default()
                };
                Beacon {
                    sign: sign(r, "경찰", "#17305c", "#ffffff"),
                    lamp: r.add_mesh(upload::sign_box([0.52, 0.13, 0.26])),
                    lit: [
                        [4.0, 0.1, 0.08],
                        [0.15, 0.7, 5.0],
                        [0.3, 0.02, 0.02],
                        [0.02, 0.06, 0.35],
                    ]
                    .map(|c| r.add_material(lamp(c))),
                }
            });
            let high = if c.kind == VehicleId::Suv {
                1.9
            } else if c.kind == VehicleId::Silver {
                1.2
            } else {
                1.5
            };
            let root = f1_gen::carview::root_matrix(c);
            let at = |x: f64, y: f64| root * DMat4::from_translation(DVec3::new(x, y, 0.25));
            r.draw(b.sign.0, b.sign.1, at(0.0, high));
            let running = world.wanted() > 0 && c.driver != DriverKind::None;
            let beat = world.tk / 14 % 4;
            let red = if running && beat < 2 { 0 } else { 2 };
            let blue = if running && beat >= 2 { 1 } else { 3 };
            r.draw(b.lamp, b.lit[red], at(-0.55, high));
            r.draw(b.lamp, b.lit[blue], at(0.55, high));
        }
    }

    fn cabs(&mut self, r: &mut Renderer, world: &World, near: impl Fn([f64; 3]) -> f64) {
        for (c, e) in world.cars.iter().zip(&world.entries) {
            if e.badge != Badge::Taxi || c.p[1] < -400.0 || near(c.p) > 160.0 {
                continue;
            }
            let (mesh, material) = *self
                .cab
                .get_or_insert_with(|| sign(r, "택시", "#fff3cf", "#1b1e22"));
            let root = f1_gen::carview::root_matrix(c);
            r.draw(
                mesh,
                material,
                root * DMat4::from_translation(DVec3::new(0.0, 1.55, 0.25)),
            );
        }
    }
}

/// A sign for the roof of a car.
fn sign(r: &mut Renderer, text: &str, back: &str, ink: &str) -> (MeshId, MaterialId) {
    let (w, h) = (128, 48);
    let mut p = Canvas::new(w, h);
    p.fill_style(back);
    p.fill_rect(0.0, 0.0, f64::from(w), f64::from(h));
    p.fill_style(ink);
    p.font(900, 34.0, false);
    p.text_align(TextAlign::Center);
    p.text_baseline(TextBaseline::Middle);
    p.fill_text(text, f64::from(w) / 2.0, 25.0, None);
    let t = r.add_texture(upload::texture(p.into_image(), true));
    (
        r.add_mesh(upload::sign_box([0.62, 0.2, 0.2])),
        r.add_material(Material {
            textures: [Some(t), None, None, None],
            unlit: true,
            cast_shadow: false,
            ..Default::default()
        }),
    )
}

/// One splinter of glass.
fn splinter() -> MeshData {
    let at = |x: f32, y: f32| Vertex {
        position: [x, y, 0.0],
        normal: [0.0, 0.0, 1.0],
        uv: [0.0; 2],
        color: [1.0; 4],
    };
    MeshData {
        vertices: vec![at(-0.5, -0.4), at(0.6, -0.2), at(0.0, 0.6)],
        indices: vec![0, 1, 2],
        ..Default::default()
    }
}

/// The inside of a lift: panels, a lamp in the ceiling and a floor.
fn room(size: f32, high: f32) -> MeshData {
    let k = size / 2.0;
    let mut m = MeshData::default();
    let mut face = |p: [[f32; 3]; 4], n: [f32; 3], c: [f32; 3]| {
        let at = m.vertices.len() as u32;
        m.vertices.extend(p.map(|position| Vertex {
            position,
            normal: n,
            uv: [0.0; 2],
            color: [c[0], c[1], c[2], 1.0],
        }));
        m.indices.extend([at, at + 1, at + 2, at, at + 2, at + 3]);
    };
    let (steel, dark) = ([0.42, 0.44, 0.45], [0.12, 0.13, 0.14]);
    let side = |a: [f32; 2], b: [f32; 2], y: [f32; 2]| {
        [
            [a[0], y[0], a[1]],
            [b[0], y[0], b[1]],
            [b[0], y[1], b[1]],
            [a[0], y[1], a[1]],
        ]
    };
    let c = [[-k, -k], [k, -k], [k, k], [-k, k]];
    let n = [
        [0.0, 0.0, 1.0],
        [-1.0, 0.0, 0.0],
        [0.0, 0.0, -1.0],
        [1.0, 0.0, 0.0],
    ];
    for i in 0..4 {
        let (a, b) = (c[i], c[(i + 1) % 4]);
        face(side(a, b, [0.0, 0.9]), n[i], dark);
        face(side(a, b, [0.9, high]), n[i], steel);
    }
    face(
        [[-k, 0.0, k], [k, 0.0, k], [k, 0.0, -k], [-k, 0.0, -k]],
        [0.0, 1.0, 0.0],
        dark,
    );
    face(
        [[-k, high, -k], [k, high, -k], [k, high, k], [-k, high, k]],
        [0.0, -1.0, 0.0],
        [2.2, 2.1, 1.9],
    );
    m
}
