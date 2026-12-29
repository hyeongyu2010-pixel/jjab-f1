//! The lit lamps of the city's traffic lights. The poles and dark heads are
//! part of the scenery; which lamp is lit follows the world's clock.

use f1_core::city::roads::Light;
use f1_core::world::World;
use f1_render::glam::{DMat4, DVec3, DVec4};
use f1_render::{DrawItem, Instance, Material, MaterialId, MeshData, MeshId, Renderer, Vertex};

/// Lamps further than this from every camera are not drawn.
const FAR: f64 = 420.0;

#[derive(Default)]
pub struct Signals {
    assets: Option<(MeshId, MeshId, MaterialId)>,
}

/// Outline points in the lamp's plane, seen from the front.
fn flat(points: &[[f32; 2]], triangles: &[[u32; 3]]) -> MeshData {
    MeshData {
        vertices: points
            .iter()
            .map(|p| Vertex {
                position: [p[0], p[1], 0.0],
                normal: [0.0, 0.0, 1.0],
                color: [1.0; 4],
                ..Vertex::default()
            })
            .collect(),
        indices: triangles.iter().flatten().copied().collect(),
        ..MeshData::default()
    }
}

fn disc() -> MeshData {
    let n = 14_u32;
    let points: Vec<[f32; 2]> = (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            [a.cos() * 0.15, a.sin() * 0.15]
        })
        .collect();
    let fan: Vec<[u32; 3]> = (1..n - 1).map(|i| [0, i, i + 1]).collect();
    flat(&points, &fan)
}

/// An arrow to the driver's left (-x).
fn arrow() -> MeshData {
    flat(
        &[
            [-0.16, 0.0],
            [-0.02, -0.13],
            [-0.02, 0.13],
            [-0.02, -0.04],
            [0.15, -0.04],
            [0.15, 0.04],
            [-0.02, 0.04],
        ],
        &[[0, 1, 2], [3, 4, 5], [3, 5, 6]],
    )
}

impl Signals {
    pub fn draw(&mut self, r: &mut Renderer, world: &World, eyes: &[DVec3]) {
        let Some((roads, time)) = world.signals() else {
            return;
        };
        let (disc, arrow, material) = *self.assets.get_or_insert_with(|| {
            (
                r.add_mesh(disc()),
                r.add_mesh(arrow()),
                r.add_material(Material {
                    unlit: true,
                    cast_shadow: false,
                    ..Default::default()
                }),
            )
        });
        for h in &roads.heads {
            let at = DVec3::from_array(h.p);
            let [fx, fz] = h.face;
            let face = DVec3::new(fx, 0.0, fz);
            let seen = eyes
                .iter()
                .any(|e| e.distance(at) < FAR && (*e - at).dot(face) > 0.0);
            if !seen {
                continue;
            }
            let (x, mesh, color) = match roads.light(h.node, h.dir, time) {
                Light::Red => (-0.54, disc, [5.0, 0.12, 0.07]),
                Light::Yellow => (-0.18, disc, [4.2, 1.9, 0.1]),
                Light::Arrow => (0.18, arrow, [0.15, 3.6, 1.1]),
                Light::Green => (0.54, disc, [0.15, 3.6, 1.1]),
            };
            let right = DVec3::new(fz, 0.0, -fx);
            let p = at + right * x + face * 0.17;
            // Far lamps keep about a pixel and a half on screen.
            let near = eyes.iter().map(|e| e.distance(at)).fold(f64::MAX, f64::min);
            let k = (near / 130.0).clamp(1.0, 2.2);
            r.draw_item(DrawItem {
                mesh,
                material,
                instance: Instance {
                    transform: DMat4::from_cols(
                        (right * k).extend(0.0),
                        DVec4::Y * k,
                        face.extend(0.0),
                        p.extend(1.0),
                    ),
                    color: [color[0], color[1], color[2], 1.0],
                    ..Default::default()
                },
                views: !0,
            });
        }
    }
}
