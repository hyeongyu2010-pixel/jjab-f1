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
