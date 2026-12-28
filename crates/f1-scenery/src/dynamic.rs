//! Geometry that moves at run time: the racing line (`fx.js`), the map beacon
//! (`bigmap.js`), and the tow rope, hook and aim marker (`ropeview.js`).
//! Each comes with its own [`Material`]; texture ids are not used.

use std::f64::consts::TAU;

use f1_core::jsmath::{self, hypot, hypot3};
use f1_core::track::Track;
use f1_gen::geom::{merge, unit, v3, DQuat, DVec3};
use glam::{DMat3, DMat4};

use crate::builder::{hex, mesh_of, v4};
use crate::prims::{self, cylinder_ex, moved, ring, tube_geometry};
use crate::types::*;

/// The racing line ribbon. `uv` is `(distance, side)`, `extra.a.x` the target
/// speed (see [`set_line_profile`]); write `user[0] = [speed, car distance,
/// track length, 0]` every frame.
pub fn racing_line(t: &Track) -> (Mesh, Material) {
    let n = t.n;
    let mut mesh = Mesh::default();
    for i in 0..=n {
        let k = i % n;
        for s in [-1.0, 1.0] {
            let o = t.at(k as f64, f64::from(t.line[k]) + s * 0.17);
            mesh.vertices.push(Vertex {
                position: [o.x as f32, (o.y + 0.015) as f32, o.z as f32],
                normal: [0.0, 1.0, 0.0],
                uv: [(i as f64 * t.ds) as f32, s as f32],
                color: [1.0; 4],
            });
            mesh.extra.push(Extra::default());
        }
        if i < n {
            let a = (i * 2) as u32;
            mesh.indices.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
    }
    let mut user = [[0.0; 4]; 8];
    user[0][2] = t.len as f32;
    let material = Material {
        shader: Shader::RacingLine,
        blend: Blend::Alpha,
        double_sided: true,
        unlit: true,
        depth_write: false,
        depth_bias: 6,
        order: 6,
        user,
        ..Default::default()
    };
    (mesh, material)
}

/// `setProfile`: the target speed per track sample.
pub fn set_line_profile(line: &mut Mesh, speed: &[f32]) {
    let n = line.extra.len() / 2 - 1;
    for (i, e) in line.extra.iter_mut().enumerate() {
        e.a[0] = speed[(i / 2) % n];
    }
}

/// The 46 m light column; place it at the target point.
pub fn beacon() -> (Mesh, Material) {
    let g = moved(cylinder_ex(1.5, 1.5, 46.0, 28, 1, true), 0.0, 23.0, 0.0);
    let material = Material {
        shader: Shader::Beacon,
        blend: Blend::Additive,
        double_sided: true,
        unlit: true,
        fog: false,
        depth_write: false,
        order: 940,
        ..Default::default()
    };
    (mesh_of(&g), material)
}

fn standard(color: &str, roughness: f32, metalness: f32, double_sided: bool) -> Material {
    Material {
        color: v4(hex(color), 1.0),
        roughness,
        metalness,
        double_sided,
        ..Default::default()
    }
}

pub fn cable() -> Mesh {
    mesh_of(&moved(
        cylinder_ex(0.014, 0.014, 1.0, 6, 1, false),
        0.0,
        0.5,
        0.0,
    ))
}

pub fn rope_material() -> Material {
    standard("#3a3d40", 0.42, 0.8, true)
}

pub fn hook() -> (Mesh, Material) {
    #[rustfmt::skip]
    let points = [
        [0.0, 0.0, 0.16], [0.0, 0.0, 0.05], [0.0, 0.015, -0.03], [0.0, -0.05, -0.12],
        [0.0, -0.13, -0.07], [0.0, -0.12, 0.02], [0.0, -0.07, 0.035],
    ];
    let g = tube_geometry(&points, 26, 0.022, 8);
    (mesh_of(&g), standard("#e0a21a", 0.38, 0.55, false))
}

/// What the rope is doing this frame.
#[derive(Clone, Copy, Debug)]
pub struct Rope {
    pub from: [f64; 3],
    /// The far end: the flying hook or the towed car.
    pub to: [f64; 3],
    pub length: f64,
    pub tension: f64,
    pub flying: bool,
    /// Seconds since the rope appeared.
    pub time: f64,
}

/// The rope tube (world space) and the hook transform.
pub fn rope(r: &Rope) -> (Mesh, DMat4) {
    const N: usize = 28;
    const M: usize = 6;
    let (a, b) = (DVec3::from(r.from), DVec3::from(r.to));
    let d = b - a;
    let mut dist = hypot3(d.x, d.y, d.z);
    if dist == 0.0 {
        dist = 0.01;
    }
    let slack = jsmath::max(0.0, r.length - dist);
    let sag = jsmath::min(1.6 + dist * 0.1, (0.375 * dist * slack).sqrt() * 0.9);
    let taut = jsmath::min(1.0, r.tension / 6e4);
    let mut l = hypot(d.x, d.z);
    if l == 0.0 {
        l = 0.01;
    }
    let (sx, sz) = (-d.z / l, d.x / l);
    let shake = taut * 0.025 * jsmath::sin(r.time * 90.0);
    let floor = jsmath::min(a.y, b.y) - 0.28;
    let wobble = if r.flying { 0.35 } else { 0.0 };
    let mut mesh = Mesh::default();
    let mut near_end = DVec3::ZERO;
    for i in 0..=N {
        let u = i as f64 / N as f64;
        let q = 4.0 * u * (1.0 - u);
        let s = jsmath::sin(u * 3.1416);
        let c = shake * s + wobble * jsmath::sin(u * 14.0 + r.time * 30.0) * q * 0.35;
        let p = v3(
            a.x + d.x * u + sx * c,
            jsmath::max(floor, a.y + d.y * u - sag * q + shake * s * 0.6),
            a.z + d.z * u + sz * c,
        );
        for j in 0..M {
            let e = j as f64 / M as f64 * 6.2832;
            let (ea, eb) = (jsmath::cos(e), jsmath::sin(e));
            let n = v3(sx * ea, eb, sz * ea);
            let v = p + n * 0.021;
            if i == N - 2 && j == 0 {
                near_end = v;
            }
            mesh.vertices.push(Vertex {
                position: v.as_vec3().to_array(),
                normal: n.as_vec3().to_array(),
                uv: [0.0; 2],
                color: [1.0; 4],
            });
        }
    }
    for i in 0..N {
        for j in 0..M {
            let p = (i * M + j) as u32;
            let q = (i * M + (j + 1) % M) as u32;
            let m = M as u32;
            mesh.indices.extend([p, p + m, q, q, p + m, q + m]);
        }
    }
    // `lookAt`: +Z toward the point near the end.
    let z = unit(near_end - b);
    let x = unit(DVec3::Y.cross(z));
    let turn = DMat3::from_cols(x, z.cross(x), z);
    let hook = DMat4::from_translation(b) * DMat4::from_mat3(turn);
    (mesh, hook)
}

/// The yellow marker over a car that can be hooked.
pub fn aim() -> (Mesh, Material) {
    let g = merge((0..4).map(|i| ring(0.42, 0.5, 10, f64::from(i) * 1.5708 + 0.25, 1.07)));
    let material = Material {
        color: [2.6, 1.7, 0.1, 0.85],
        blend: Blend::Alpha,
        double_sided: true,
        unlit: true,
        fog: false,
        depth_write: false,
        depth_test: false,
        order: 950,
        ..Default::default()
    };
    (mesh_of(&g), material)
}

/// Faces the camera, spins and keeps a readable size.
pub fn aim_transform(car: [f64; 3], camera: DVec3, camera_rotation: DQuat, time: f64) -> DMat4 {
    let p = v3(car[0], car[1] + 0.15, car[2]);
    let r = camera_rotation * DQuat::from_rotation_z((time * 1.4) % TAU);
    let k = jsmath::max(1.6, p.distance(camera) * 0.05) * (1.0 + 0.08 * jsmath::sin(time * 7.0));
    prims::trs(p, r, DVec3::splat(k))
}
