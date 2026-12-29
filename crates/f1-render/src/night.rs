//! Night: how the globals darken, the street lamps' light seen from above, and
//! the head lamps. All of it is zero without `Look::night`.
use crate::gpu::{Globals, Gpu};
use crate::sky::Look;
use glam::{DVec3, Vec3};

/// Head lamps lighting a frame.
pub const MAX_BEAMS: usize = 6;

/// Light falling on the ground, as a map of the world from above.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LampMap {
    pub size: [u32; 2],
    /// `[x0, z0, x1, z1]` metres.
    pub rect: [f32; 4],
    /// Heights that alpha 0 and 255 stand for.
    pub heights: [f32; 2],
    /// Square root of the light's color, and the height it falls on.
    pub texels: Vec<[u8; 4]>,
}

#[derive(Clone, Copy, Debug)]
pub struct Beam {
    pub position: DVec3,
    pub direction: Vec3,
}

/// 0 by day and at dusk, 1 at night.
pub(crate) fn dark(look: &Look) -> f32 {
    ((look.night - 0.5) * 2.).clamp(0., 1.)
}

pub(crate) fn upload(gpu: &Gpu, map: &LampMap) -> wgpu::TextureView {
    let [width, height] = map.size;
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("street lamps"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    gpu.queue.write_texture(
        texture.as_image_copy(),
        bytemuck::cast_slice(&map.texels),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: None,
        },
        size,
    );
    texture.create_view(&Default::default())
}

pub(crate) fn apply(
    look: &Look,
    lamps: Option<&LampMap>,
    beams: &[Beam],
    camera: DVec3,
    g: &mut Globals,
) {
    if look.night <= 0. {
        return;
    }
    let dark = dark(look);
    // a low red sun turns into a faint blue moon
    let light = [
        0.72 + (0.055 - 0.72) * dark,
        0.44 + (0.072 - 0.44) * dark,
        0.22 + (0.115 - 0.22) * dark,
    ];
    for (c, l) in g.sun_color.iter_mut().zip(light) {
        *c *= l;
    }
    // the town's light scatters into its shadows
    g.sun_color[3] *= 1. + 1.6 * dark;
    let map = lamps.map_or([0.; 4], |m| m.rect);
    g.lamp_rect = map;
    let heights = lamps.map_or([0.; 2], |m| m.heights);
    let count = beams.len().min(MAX_BEAMS);
    g.night = [look.night, count as f32, heights[0], heights[1]];
    for (i, b) in beams.iter().take(MAX_BEAMS).enumerate() {
        let p = (b.position - camera).as_vec3();
        g.beams[i * 2] = [p.x, p.y, p.z, 0.];
        g.beams[i * 2 + 1] = [b.direction.x, b.direction.y, b.direction.z, 0.];
    }
}
