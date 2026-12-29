//! f1-gen's CPU data in f1-render's formats.

use f1_gen::geom::Geo;
use f1_gen::paint::Image;
use f1_render::{Extra, MeshData, Skin, TextureData, Vertex};

pub fn mesh(g: &Geo) -> MeshData {
    let s = g.streams();
    MeshData {
        vertices: (0..s.positions.len())
            .map(|i| Vertex {
                position: s.positions[i],
                normal: s.normals[i],
                uv: s.uvs[i],
                color: s.colors[i],
            })
            .collect(),
        extra: s
            .extra
            .iter()
            .map(|&a| Extra {
                a,
                ..Default::default()
            })
            .collect(),
        skin: s
            .joints
            .iter()
            .zip(&s.weights)
            .map(|(&joints, &weights)| Skin { joints, weights })
            .collect(),
        indices: s.indices,
    }
}

/// `mesh` with identical vertices shared, for geometry uploaded once.
pub fn welded(g: &Geo) -> MeshData {
    let mut data = mesh(g);
    data.weld();
    data
}

pub fn texture(image: Image, mipmaps: bool) -> TextureData {
    TextureData {
        width: image.width,
        height: image.height,
        rgba: image.rgba,
        srgb: image.srgb,
        repeat: false,
        mipmaps,
    }
}

/// A box whose front and back show the whole texture and whose other sides
/// take its corner.
pub fn sign_box(size: [f32; 3]) -> MeshData {
    let [w, h, d] = size.map(|v| v / 2.0);
    let mut m = MeshData::default();
    let mut face = |n: [f32; 3], u: [f32; 3], whole: bool| {
        let v = [
            n[1] * u[2] - n[2] * u[1],
            n[2] * u[0] - n[0] * u[2],
            n[0] * u[1] - n[1] * u[0],
        ];
        let at = m.vertices.len() as u32;
        for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let p: [f32; 3] = std::array::from_fn(|k| n[k] + u[k] * a + v[k] * b);
            m.vertices.push(Vertex {
                position: [p[0] * w, p[1] * h, p[2] * d],
                normal: n,
                uv: if whole {
                    [(a + 1.0) / 2.0, (1.0 - b) / 2.0]
                } else {
                    [0.01, 0.01]
                },
                color: [1.0; 4],
            });
        }
        m.indices.extend([at, at + 1, at + 2, at, at + 2, at + 3]);
    };
    face([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], true);
    face([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], true);
    face([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], false);
    face([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], false);
    face([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], false);
    m
}
