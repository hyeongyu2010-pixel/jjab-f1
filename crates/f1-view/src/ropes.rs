//! `ropeview.js`: the tow rope with its hook, and the marker over a car that
//! can be hooked. The geometry comes from `f1_scenery::dynamic`.

use f1_core::physics::Car;
use f1_core::rope::{Rope, RopeState};
use f1_render::glam::{DMat4, DQuat, DVec3};
use f1_render::material::hex_linear;
use f1_render::{
    Blend, Camera, DrawItem, Material, MaterialId, MeshData, MeshId, Renderer, Vertex,
};
use f1_scenery::dynamic;

fn mesh_data(mesh: &f1_scenery::Mesh) -> MeshData {
    MeshData {
        vertices: mesh
            .vertices
            .iter()
            .map(|v| Vertex {
                position: v.position,
                normal: v.normal,
                uv: v.uv,
                color: v.color,
            })
            .collect(),
        indices: mesh.indices.clone(),
        ..Default::default()
    }
}

/// The hook mesh and materials every rope and marker shares.
pub struct RopeAssets {
    hook: MeshId,
    ring: MeshId,
    cable: MeshId,
    materials: [MaterialId; 4],
}

impl RopeAssets {
    pub fn new(r: &mut Renderer) -> RopeAssets {
        let hook = r.add_mesh(mesh_data(&dynamic::hook().0));
        let ring = r.add_mesh(mesh_data(&dynamic::aim().0));
        let cable = r.add_mesh(mesh_data(&dynamic::cable()));
        let rope = Material {
            double_sided: true,
            ..Material::standard(hex_linear(0x3a3d40), 0.42, 0.8)
        };
        let metal = Material::standard(hex_linear(0xe0a21a), 0.38, 0.55);
        let marker = Material {
            color: [2.6, 1.7, 0.1, 0.85],
            blend: Blend::Alpha,
            double_sided: true,
            unlit: true,
            fog: false,
            cast_shadow: false,
            depth_write: Some(false),
            depth_test: false,
            order: 950,
            ..Default::default()
        };
        let steel = Material::standard(hex_linear(0x8d9296), 0.42, 0.75);
        RopeAssets {
            hook,
            ring,
            cable,
            materials: [rope, metal, marker, steel].map(|m| r.add_material(m)),
        }
    }

    /// Queues the tow truck's winch cable between two points (`Tow::cable`).
    pub fn cable(&self, r: &mut Renderer, [a, b]: [[f64; 3]; 2]) {
        let (a, b) = (DVec3::from_array(a), DVec3::from_array(b));
        let Some(along) = (b - a).try_normalize() else {
            return;
        };
        let at = DMat4::from_scale_rotation_translation(
            DVec3::new(1.0, a.distance(b), 1.0),
            DQuat::from_rotation_arc(DVec3::Y, along),
            a,
        );
        r.draw(self.cable, self.materials[3], at);
    }

    /// Queues the hook marker over `car`, facing `camera`. `time` is how long
    /// it has been showing.
    pub fn aim(&self, r: &mut Renderer, car: &Car, camera: &Camera, time: f64, views: u8) {
        let turn = DMat4::look_to_rh(
            DVec3::ZERO,
            camera.forward().as_dvec3(),
            camera.up.as_dvec3(),
        );
        let turn = DQuat::from_mat4(&turn).inverse();
        let at = dynamic::aim_transform(car.p, camera.position, turn, time);
        r.draw_item(DrawItem {
            mesh: self.ring,
            material: self.materials[2],
            instance: at.into(),
            views,
        });
    }
}

/// One rope.
#[derive(Default)]
pub struct RopeView {
    mesh: Option<MeshId>,
    time: f64,
}

impl RopeView {
    pub fn update(&mut self, r: &mut Renderer, assets: &RopeAssets, rope: &Rope, dt: f64) {
        self.time += dt;
        let flying = rope.k == RopeState::Fly;
        let (mesh, hook) = dynamic::rope(&dynamic::Rope {
            from: rope.a,
            to: if flying { rope.h } else { rope.b },
            length: rope.len,
            tension: rope.tension,
            flying,
            time: self.time,
        });
        let data = mesh_data(&mesh);
        let id = match self.mesh {
            Some(id) => {
                r.update_mesh(id, data);
                id
            }
            None => *self.mesh.insert(r.add_mesh(data)),
        };
        r.draw(id, assets.materials[0], DMat4::IDENTITY);
        r.draw(assets.hook, assets.materials[1], hook);
    }

    pub fn remove(self, r: &mut Renderer) {
        if let Some(mesh) = self.mesh {
            r.remove_mesh(mesh);
        }
    }
}
