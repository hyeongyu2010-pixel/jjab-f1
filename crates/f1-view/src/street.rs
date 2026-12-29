//! What stands and drives in the city besides the cars of the race: cars
//! parked at the kerb and the lamps on taxi roofs.

use std::collections::HashMap;

use f1_core::city::kerb::CIVIL;
use f1_core::physics::Car;
use f1_core::vehicles::{SpecPatch, TyreId};
use f1_core::world::{Badge, World};
use f1_gen::paint::{Canvas, TextAlign, TextBaseline};
use f1_render::glam::{DMat4, DVec3, DVec4};
use f1_render::{Material, MaterialId, MeshId, Renderer};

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
    }

    fn cabs(&mut self, r: &mut Renderer, world: &World, near: impl Fn([f64; 3]) -> f64) {
        for (c, e) in world.cars.iter().zip(&world.entries) {
            if e.badge != Badge::Taxi || c.p[1] < -400.0 || near(c.p) > 160.0 {
                continue;
            }
            let (mesh, material) = *self.cab.get_or_insert_with(|| {
                let (w, h) = (128, 48);
                let mut p = Canvas::new(w, h);
                p.fill_style("#fff3cf");
                p.fill_rect(0.0, 0.0, f64::from(w), f64::from(h));
                p.fill_style("#1b1e22");
                p.font(900, 34.0, false);
                p.text_align(TextAlign::Center);
                p.text_baseline(TextBaseline::Middle);
                p.fill_text("택시", f64::from(w) / 2.0, 25.0, None);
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
            });
            let root = f1_gen::carview::root_matrix(c);
            r.draw(
                mesh,
                material,
                root * DMat4::from_translation(DVec3::new(0.0, 1.55, 0.25)),
            );
        }
    }
}
