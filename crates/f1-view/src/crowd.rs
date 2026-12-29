//! Draws the people of the city: two meshes, instanced.

use f1_core::city::crowd::{Crowd, Mood};
use f1_core::world::World;
use f1_gen::citizen::Citizen;
use f1_gen::paint::Color;
use f1_render::glam::{DMat4, DVec3};
use f1_render::{
    DrawItem, Extra, Instance, Material, MaterialId, MeshData, MeshId, Renderer, Vertex,
};

/// Distance to the coarse mesh, and where people end.
const NEAR: f64 = 32.0;
const FAR: f64 = 175.0;

const TOPS: [&str; 14] = [
    "#e9e7e1", "#1d2126", "#34445c", "#7c8288", "#b9b2a2", "#5b2b2c", "#2f4a3c", "#c7cdd3",
    "#8d6a45", "#27303f", "#d8b04a", "#a44a3a", "#6f8ba8", "#d9a7a0",
];

#[derive(Default)]
pub struct CrowdView {
    assets: Option<Assets>,
}

struct Assets {
    meshes: [MeshId; 2],
    /// Casting a shadow and not.
    materials: [MaterialId; 2],
    tops: Vec<[f32; 4]>,
}

fn mesh(c: Citizen) -> MeshData {
    MeshData {
        vertices: c
            .position
            .iter()
            .zip(&c.normal)
            .map(|(&position, &normal)| Vertex {
                position,
                normal,
                color: [1.0; 4],
                ..Vertex::default()
            })
            .collect(),
        extra: c
            .part
            .iter()
            .map(|&a| Extra {
                a,
                ..Extra::default()
            })
            .collect(),
        indices: c.index,
        ..MeshData::default()
    }
}

/// The angle a leg swings to at `speed`, and the metres one full cycle covers.
fn stride(speed: f64) -> (f64, f64) {
    let a = (0.16 + speed * 0.19).min(0.78) * (speed / 0.35).min(1.0);
    (
        a,
        4.0 * 0.92 * a.max(0.16).sin() * if speed > 2.4 { 1.35 } else { 1.0 },
    )
}

impl CrowdView {
    pub fn draw(&mut self, r: &mut Renderer, world: &World, eyes: &[DVec3]) {
        let Some(crowd) = &world.crowd else { return };
        let a = self.assets.get_or_insert_with(|| {
            let material = Material {
                shader: r.add_shader(f1_gen::shaders::CITIZEN),
                roughness: 0.85,
                ..Default::default()
            };
            Assets {
                meshes: [
                    r.add_mesh(mesh(Citizen::new(12, true))),
                    r.add_mesh(mesh(Citizen::new(5, false))),
                ],
                materials: [
                    r.add_material(material.clone()),
                    r.add_material(Material {
                        cast_shadow: false,
                        ..material
                    }),
                ],
                tops: TOPS
                    .iter()
                    .map(|c| {
                        let [r, g, b] = Color::parse(c).linear();
                        [r, g, b, 1.0]
                    })
                    .collect(),
            }
        });
        let staff = world.staff.iter().map(|s| &s.who);
        for q in crowd.people.iter().chain(staff).filter(|q| q.on) {
            let at = DVec3::from_array(q.p);
            let d = eyes.iter().map(|e| e.distance(at)).fold(f64::MAX, f64::min);
            if d > FAR {
                continue;
            }
            let (angle, cycle) = stride(q.speed);
            let phase = (q.gait / cycle).fract() * std::f64::consts::TAU;
            let seed = f64::from(q.look >> 8) / f64::from(1u32 << 24);
            let (mut pose, mut tilt) = (0.0, 0.0);
            match q.mood {
                Mood::Stand(_) => pose = 1.0,
                Mood::Dash(_) => pose = 3.0,
                Mood::Down(t) => {
                    pose = 4.0;
                    // falls quickly, gets up slowly
                    tilt = (t / 0.4).min(1.0).min(((4.5 - t) / 1.0).clamp(0.0, 1.0));
                }
                _ if q.speed > 2.4 => pose = 2.0,
                _ => {}
            }
            let tall = 0.91 + f64::from(q.look & 63) / 63.0 * 0.16;
            let wide = tall * (0.93 + f64::from(q.look >> 6 & 31) / 31.0 * 0.2);
            let transform = DMat4::from_translation(at + DVec3::Y * tilt * 0.12)
                * DMat4::from_rotation_y(Crowd::yaw(q))
                * DMat4::from_rotation_x(tilt * 1.5)
                * DMat4::from_scale(DVec3::new(wide, tall, wide));
            r.draw_item(DrawItem {
                mesh: a.meshes[usize::from(d > NEAR)],
                material: a.materials[usize::from(d > 55.0)],
                instance: Instance {
                    transform,
                    color: a.tops[(q.look >> 11) as usize % a.tops.len()],
                    param: [phase as f32, angle as f32, pose, seed as f32],
                },
                views: !0,
            });
        }
    }
}
